#!/usr/bin/env bash
# Bổ sung Pub/Sub và quyền triển khai cho dịch vụ Cloud Run đang chạy. Chạy lại không tạo trùng.
# Dịch vụ, bucket, các secret và tài khoản chạy phải có sẵn.
#
#   GCP_PROJECT_ID=… GCP_REGION=… CLOUD_RUN_SERVICE=… ONTOLOGY_GCS_URI=gs://… GITHUB_REPO=chủ/kho \
#     deploy/setup.sh [--apply]
#
# Không có --apply thì chỉ in các lệnh sẽ chạy.
# CHAT_RETENTION_DAYS=<số ngày>: tự xoá lịch sử chat cũ hơn mức này. Lệnh này THAY toàn bộ quy tắc
# vòng đời đang có của bucket, nên bỏ trống thì không đụng tới.
source "$(dirname "$0")/common.sh"
: "${ONTOLOGY_GCS_URI:?đặt ONTOLOGY_GCS_URI}"
: "${GITHUB_REPO:?đặt GITHUB_REPO, dạng chủ/kho}"
require_service

APPLY=${1:-}
BUCKET=$(cut -d/ -f3 <<<"$ONTOLOGY_GCS_URI")
FOLDER=$(cut -d/ -f4- <<<"$ONTOLOGY_GCS_URI" | sed -E 's#(^|/)[^/]*\.trig$##; s#/$##')
POOL=github

run() { # run gc <tham số gcloud>
  printf '+ gcloud'; printf ' %q' "${@:2}"; echo
  if [[ $APPLY == --apply ]]; then "$@"; fi
}
exists() { gc "$@" >/dev/null 2>&1; }

echo "# Tài khoản dịch vụ: gửi sự kiện, triển khai"
for account in "$PUSH_ACCOUNT" "$DEPLOY_ACCOUNT"; do
  exists iam service-accounts describe "$account" || run gc iam service-accounts create "${account%%@*}"
done

if [[ -n ${CHAT_RETENTION_DAYS:-} ]]; then
  rule=$(mktemp)
  trap 'rm -f "$rule"' EXIT
  printf '{"rule":[{"action":{"type":"Delete"},"condition":{"age":%d,"matchesPrefix":["%schat-logs/"]}}]}' \
    "$CHAT_RETENTION_DAYS" "${FOLDER:+$FOLDER/}" >"$rule"
  cat "$rule"; echo
  echo "# Tự xoá lịch sử chat"
  run gc storage buckets update "gs://$BUCKET" --lifecycle-file="$rule"
fi

echo "# Pub/Sub: tin ghi hỏng được gửi lại, giãn dần từ 10 giây tới 10 phút"
exists pubsub topics describe "$TOPIC" || run gc pubsub topics create "$TOPIC"
run gc pubsub topics add-iam-policy-binding "$TOPIC" --member="serviceAccount:$RUNTIME_ACCOUNT" \
  --role=roles/pubsub.publisher
endpoint="$(service_url)/events"
exists pubsub subscriptions describe ontology-chatbot-events ||
  run gc pubsub subscriptions create ontology-chatbot-events --topic="$TOPIC" --push-endpoint="$endpoint" \
    --push-auth-service-account="$PUSH_ACCOUNT" --push-auth-token-audience="$endpoint" \
    --min-retry-delay=10s --max-retry-delay=600s --expiration-period=never

echo "# GitHub Actions đăng nhập bằng OIDC, không cần khoá lưu trữ"
exists iam workload-identity-pools describe "$POOL" --location=global ||
  run gc iam workload-identity-pools create "$POOL" --location=global
exists iam workload-identity-pools providers describe "$POOL" --location=global --workload-identity-pool="$POOL" ||
  run gc iam workload-identity-pools providers create-oidc "$POOL" --location=global \
    --workload-identity-pool="$POOL" --issuer-uri=https://token.actions.githubusercontent.com \
    --attribute-mapping=google.subject=assertion.sub,attribute.repository=assertion.repository \
    --attribute-condition="assertion.repository=='$GITHUB_REPO' && assertion.ref=='refs/heads/main'"
number=$(gc projects describe "$GCP_PROJECT_ID" --format='value(projectNumber)')
pool="projects/$number/locations/global/workloadIdentityPools/$POOL"
run gc iam service-accounts add-iam-policy-binding "$DEPLOY_ACCOUNT" --role=roles/iam.workloadIdentityUser \
  --member="principalSet://iam.googleapis.com/$pool/attribute.repository/$GITHUB_REPO"
for role in roles/run.sourceDeveloper roles/serviceusage.serviceUsageConsumer; do
  run gc projects add-iam-policy-binding "$GCP_PROJECT_ID" --member="serviceAccount:$DEPLOY_ACCOUNT" \
    --role="$role" --condition=None
done
run gc iam service-accounts add-iam-policy-binding "$RUNTIME_ACCOUNT" \
  --member="serviceAccount:$DEPLOY_ACCOUNT" --role=roles/iam.serviceAccountUser

cat <<END

Biến cần đặt ở GitHub (Settings → Secrets and variables → Actions → Variables):
  GCP_PROJECT_ID       $GCP_PROJECT_ID
  GCP_REGION           $GCP_REGION
  GCP_WIF_PROVIDER     $pool/providers/$POOL
  CLOUD_RUN_SERVICE    $SERVICE
  ONTOLOGY_GCS_URI     $ONTOLOGY_GCS_URI
END
