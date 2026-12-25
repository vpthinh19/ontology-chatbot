#!/usr/bin/env bash
# Kiểm kê và dọn Secret Manager. Không bao giờ in giá trị.
#
#   deploy/secrets.sh                      liệt kê secret, số phiên bản tính tiền, dịch vụ đang dùng
#   deploy/secrets.sh set <tên>            đọc giá trị mới từ bàn phím, thêm phiên bản
#   deploy/secrets.sh prune <tên>…         liệt kê phiên bản cũ sẽ huỷ
#   deploy/secrets.sh prune <tên>… --yes   HUỶ VĨNH VIỄN các phiên bản đó, chỉ giữ bản mới nhất
#
# Google tính tiền mọi phiên bản chưa huỷ, kể cả đã tắt (disabled); miễn phí 6 phiên bản đầu.
source "$(dirname "$0")/common.sh"

versions() { gc secrets versions list "$1" --filter='state!=DESTROYED' --sort-by=~createTime --format='value(name)'; }

list() {
  local used total=0 secret count
  used=$(gc run services list --format=json | python3 -c '
import json, sys
for service in json.load(sys.stdin):
    for container in service["spec"]["template"]["spec"]["containers"]:
        for env in container.get("env", []):
            ref = env.get("valueFrom", {}).get("secretKeyRef")
            if ref: print(ref["name"], service["metadata"]["name"], ref["key"])')
  printf '%-40s %9s  %s\n' SECRET "PHIÊN BẢN" "DỊCH VỤ ĐANG DÙNG (phiên bản)"
  while read -r secret; do
    count=$(versions "$secret" | grep -c . || true)
    total=$((total + count))
    printf '%-40s %9d  %s\n' "$secret" "$count" \
      "$(awk -v name="$secret" '$1 == name { printf "%s (%s) ", $2, $3 }' <<<"$used")"
  done < <(gc secrets list --format='value(name.basename())')
  awk -v n="$total" 'BEGIN { paid = n > 6 ? n - 6 : 0
    printf "\n%d phiên bản tính tiền, khoảng %.2f USD mỗi tháng (0,06 USD × phiên bản × vùng, tính một vùng)\n", n, paid * 0.06 }'
}

set_value() {
  local value
  read -rsp "Giá trị mới của $1 (không hiện ra): " value; echo
  [[ -n $value ]] || { echo "giá trị trống, không làm gì" >&2; exit 1; }
  printf '%s' "$value" | gc secrets versions add "$1" --data-file=-
  echo "bản chạy mới của dịch vụ sẽ dùng giá trị này; huỷ giá trị cũ bằng: deploy/secrets.sh prune $1"
}

prune() {
  local confirmed='' names=() name version
  for name in "$@"; do if [[ $name == --yes ]]; then confirmed=yes; else names+=("$name"); fi; done
  for name in "${names[@]}"; do
    # Bản mới nhất phải đang bật, nếu không thì huỷ các bản kia là mất giá trị đang dùng.
    if [[ $(gc secrets versions describe latest --secret="$name" --format='value(state)') != [Ee][Nn][Aa][Bb][Ll][Ee][Dd] ]]; then
      echo "$name: bản mới nhất không ở trạng thái bật, bỏ qua" >&2
      continue
    fi
    while read -r version; do
      if [[ $confirmed ]]; then
        gc secrets versions destroy "$version" --secret="$name"
      else
        echo "sẽ huỷ vĩnh viễn: $name phiên bản $version"
      fi
    done < <(versions "$name" | tail -n +2)
  done
  [[ $confirmed ]] || echo "chưa huỷ gì; thêm --yes để huỷ. Dịch vụ ghim số phiên bản cũ sẽ không khởi động lại được."
}

case ${1:-list} in
  list) list ;;
  set) set_value "${2:?nêu tên secret}" ;;
  prune) shift; : "${1:?nêu tên secret}"; prune "$@" ;;
  *) echo "lệnh lạ: $1" >&2; exit 2 ;;
esac
