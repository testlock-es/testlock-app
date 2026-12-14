#!/bin/sh
# Desinstalación completa de TestLock en macOS: sudo sh uninstall.sh
set -e
launchctl bootout system /Library/LaunchDaemons/es.testlock.agent.plist 2>/dev/null || true
/Applications/TestLock.app/Contents/MacOS/testlock-agent unlock 2>/dev/null || true
rm -f /Library/LaunchDaemons/es.testlock.agent.plist
rm -rf /Applications/TestLock.app "/Library/Application Support/TestLock" /Users/Shared/TestLock /Library/Logs/TestLock
echo "TestLock desinstalado."
