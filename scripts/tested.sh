#!/usr/bin/env bash
# Etiketin gösterdiği commit ana dalda testleri geçti mi: bash scripts/tested.sh <commit>
# Koşu sürüyorsa bitmesini bekler; koşu yoksa ya da düştüyse yayını durdurur.
set -euo pipefail
sha=$1 wait=${WAIT:-30} tries=${TRIES:-120}
none=0
for _ in $(seq "$tries"); do
  run=$(gh run list --repo "$GITHUB_REPOSITORY" --workflow ci.yml --branch main --event push --commit "$sha" --limit 1 --json databaseId --jq '.[0].databaseId // empty')
  if [ -z "$run" ]; then
    # ana dal ile etiket birlikte gönderilince koşu birkaç saniye geç görünebilir
    none=$((none + 1))
    [ "$none" -ge 10 ] && { echo "::error::$sha ana dalda test edilmemiş: önce main'e gönderin"; exit 1; }
  else
    # iki sistemin sonucu, ör. "success success"; süren iş "bekliyor"
    got=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$run/jobs" --jq '[.jobs[] | select(.name | startswith("test (")) | .conclusion // "bekliyor"] | join(" ")')
    echo "koşu $run: ${got:-bekliyor}"
    case " $got " in
      *" failure "* | *" cancelled "* | *" timed_out "* | *" skipped "*) echo "::error::$sha ana dalda testleri geçmedi"; exit 1 ;;
      " success success ") exit 0 ;;
    esac
  fi
  sleep "$wait"
done
echo "::error::testler beklenen sürede bitmedi"
exit 1
