#!/bin/sh
set -e
if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
  systemctl disable --now testlock-agent.service || true
fi
/usr/bin/testlock-agent unlock >/dev/null 2>&1 || true
exit 0
