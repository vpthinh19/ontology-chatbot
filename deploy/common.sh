# Phần dùng chung; các script khác nạp bằng `source`.
# shellcheck shell=bash
set -euo pipefail

: "${GCP_PROJECT_ID:?đặt GCP_PROJECT_ID}"
: "${GCP_REGION:?đặt GCP_REGION, ví dụ asia-southeast1}"

RUNTIME_ACCOUNT="ontology-chatbot-runtime@$GCP_PROJECT_ID.iam.gserviceaccount.com"
PUSH_ACCOUNT="ontology-chatbot-push@$GCP_PROJECT_ID.iam.gserviceaccount.com"
DEPLOY_ACCOUNT="ontology-chatbot-deploy@$GCP_PROJECT_ID.iam.gserviceaccount.com"
TOPIC="projects/$GCP_PROJECT_ID/topics/ontology-chatbot-events"

# Biến môi trường của dịch vụ → tên secret. Tổng cộng bốn secret, mỗi secret một phiên bản.
declare -A SECRETS=(
  [ONTCHATBOT_LLM_API_KEY]=ontology-chatbot-llm-api-key
  [ONTCHATBOT_LLM_API_KEY_GEMINI]=ontology-chatbot-gemini-key
  [ONTCHATBOT_BACKEND_TOKEN]=ontology-chatbot-backend-token
  [ONTCHATBOT_ADMIN_TOKEN]=ontology-chatbot-admin-token
)

gc() { gcloud --project="$GCP_PROJECT_ID" --quiet "$@"; }

# Đặt SERVICE là dịch vụ Cloud Run đang chạy. Sai tên thì dừng, để không sinh ra dịch vụ thứ hai.
require_service() {
  SERVICE=${CLOUD_RUN_SERVICE:?đặt CLOUD_RUN_SERVICE là tên dịch vụ đang chạy}
  gc run services describe "$SERVICE" --region="$GCP_REGION" --format='value(metadata.name)' >/dev/null || {
    echo "không đọc được dịch vụ $SERVICE ở $GCP_REGION; dừng lại" >&2
    exit 1
  }
}

service_url() { gc run services describe "$SERVICE" --region="$GCP_REGION" --format='value(status.url)'; }
