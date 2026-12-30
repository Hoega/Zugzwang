#!/bin/sh
# Weekly on the VPS (cron): pull postgres and rebuild the backend on fresh base
# images so security fixes land even when no code is deployed.
# /etc/cron.d/zugzwang-refresh:
#   15 5 * * 0 root /root/Zugzwang/scripts/refresh-images.sh >> /var/log/zugzwang-refresh.log 2>&1
set -e
cd /root/Zugzwang
echo "== $(date -Is)"
docker compose -f docker-compose.prod.yml pull --ignore-buildable -q
docker compose -f docker-compose.prod.yml build --pull -q
docker compose -f docker-compose.prod.yml up -d
docker image prune -f
