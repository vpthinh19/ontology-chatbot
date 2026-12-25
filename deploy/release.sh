#!/usr/bin/env bash
# Đưa binary lên Cloud Run, không qua Docker:
#
#   GCP_PROJECT_ID=… GCP_REGION=… CLOUD_RUN_SERVICE=… ONTOLOGY_GCS_URI=gs://… \
#     deploy/release.sh <thư mục chỉ chứa binary>
#
# Bản mới nhận địa chỉ thử trước; trả lời đúng mới được nhận người dùng. Các bản cũ hơn bản vừa thay bị xoá.
source "$(dirname "$0")/common.sh"
: "${ONTOLOGY_GCS_URI:?đặt ONTOLOGY_GCS_URI}"
source_dir=${1:?nêu thư mục chứa binary ontchatbot}
[[ -x $source_dir/ontchatbot ]] || { echo "không thấy $source_dir/ontchatbot" >&2; exit 1; }
require_service

secrets=$(for name in "${!SECRETS[@]}"; do printf '%s=%s:latest,' "$name" "${SECRETS[$name]}"; done)
environment="ONTCHATBOT_ONTOLOGY_GCS_URI=$ONTOLOGY_GCS_URI,ONTCHATBOT_PUBSUB_TOPIC=$TOPIC"
environment+=",ONTCHATBOT_PUBSUB_AUDIENCE=$(service_url)/events,ONTCHATBOT_PUBSUB_SERVICE_ACCOUNT=$PUSH_ACCOUNT"

describe() { gc run services describe "$SERVICE" --region="$GCP_REGION" --format="$1"; }
# Bản đang nhận người dùng: giữ lại để còn chỗ quay về.
previous=$(describe json | python3 -c '
import json, sys
print(*(t["revisionName"] for t in json.load(sys.stdin)["status"]["traffic"] if t.get("percent")))')

# gen1: khởi động nguội nhanh hơn gen2 và nhận bộ nhớ dưới 512 MiB.
gc beta run deploy "$SERVICE" --region="$GCP_REGION" \
  --source="$source_dir" --no-build --base-image=osonly24 \
  --command=./ontchatbot --args=serve,--host,0.0.0.0 \
  --service-account="$RUNTIME_ACCOUNT" \
  --set-env-vars="$environment" --set-secrets="${secrets%,}" \
  --execution-environment=gen1 --cpu=1 --memory=256Mi --cpu-boost \
  --concurrency=40 --min-instances=0 --max-instances=3 --timeout=90 \
  --labels="commit=${GITHUB_SHA:-local}" \
  --tag=candidate --no-traffic

revision=$(describe 'value(status.latestCreatedRevisionName)')
candidate=$(describe json | python3 -c '
import json, sys
print(next(t["url"] for t in json.load(sys.stdin)["status"]["traffic"] if t.get("tag") == "candidate"))')

# Không gửi khoá thì phải nhận 401: dịch vụ đã nạp xong ontology và đang kiểm khoá.
status=$(curl --silent --output /dev/null --write-out '%{http_code}' --retry 5 --retry-all-errors \
  --max-time 20 "$candidate/health" || true)
if [[ $status != 401 ]]; then
  echo "bản $revision trả HTTP $status thay vì 401; người dùng vẫn ở bản cũ" >&2
  exit 1
fi
gc run services update-traffic "$SERVICE" --region="$GCP_REGION" --to-revisions="$revision=100"
echo "đã chuyển người dùng sang $revision"
echo "quay lại bản cũ: gcloud run services update-traffic $SERVICE --region=$GCP_REGION --to-revisions=${previous:-<bản cũ>}=100"

# Chỉ giữ bản mới và bản vừa thay. Xoá không được thì để lần sau, deploy vẫn tính là xong.
for old in $(gc run revisions list --service="$SERVICE" --region="$GCP_REGION" --format='value(metadata.name)'); do
  [[ " $revision $previous " == *" $old "* ]] ||
    gc run revisions delete "$old" --region="$GCP_REGION" || echo "chưa xoá được $old" >&2
done
