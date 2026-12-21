#!/bin/bash
# Sets up the automatic cleanup (scripts/auto-clean.sh, scripts/auto-clean.ps1) on each machine. Run from the Mac:
#   scripts/auto-clean-install.sh mac       a LaunchAgent running auto-clean.sh every two hours
#                                           (log: ~/Library/Logs/chartizer-auto-clean.log)
#   scripts/auto-clean-install.sh linux     in the Linux VM (ssh chartizer-linux): a cron job every two hours and a
#                                           daily fstrim, so the VM's disk file on the Mac shrinks after deletions
#   scripts/auto-clean-install.sh windows   in the Windows VM (ssh chartizer-win): a daily scheduled task
#   scripts/auto-clean-install.sh all       all three
#   scripts/auto-clean-install.sh remove    takes the Mac's LaunchAgent away again
# Running it again replaces what it set up before.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd -P)
LABEL=local.chartizer.auto-clean
PLIST=~/Library/LaunchAgents/$LABEL.plist

mac() {
  mkdir -p ~/Library/LaunchAgents ~/Library/Logs
  cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key><array><string>/bin/bash</string><string>$HERE/auto-clean.sh</string></array>
  <key>EnvironmentVariables</key><dict><key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string></dict>
  <key>StartInterval</key><integer>7200</integer>
  <key>LowPriorityIO</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>$HOME/Library/Logs/chartizer-auto-clean.log</string>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/chartizer-auto-clean.log</string>
</dict></plist>
EOF
  launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
  launchctl bootstrap "gui/$(id -u)" "$PLIST"
  echo "mac: $LABEL runs every two hours"
}

linux() {
  scp -q "$HERE/auto-clean.sh" chartizer-linux:.local/bin/chartizer-auto-clean.sh
  ssh chartizer-linux 'chmod +x ~/.local/bin/chartizer-auto-clean.sh
    (crontab -l 2>/dev/null | grep -v chartizer-auto-clean
     echo "17 */2 * * * \$HOME/.local/bin/chartizer-auto-clean.sh >> \$HOME/.cache/chartizer-auto-clean.log 2>&1") | crontab -
    sudo mkdir -p /etc/systemd/system/fstrim.timer.d
    printf "[Timer]\nOnCalendar=\nOnCalendar=daily\n" | sudo tee /etc/systemd/system/fstrim.timer.d/daily.conf >/dev/null
    sudo systemctl daemon-reload && sudo systemctl enable --now fstrim.timer >/dev/null'
  echo "linux: cron every two hours, fstrim daily"
}

windows() {
  scp -q "$HERE/auto-clean.ps1" chartizer-win:auto-clean.ps1
  # Task Scheduler's defaults refuse to start on battery (the VM reports the Mac's) and drop a run the VM was off for.
  ssh chartizer-win 'powershell -NoProfile -Command -' <<'EOF'
$a = New-ScheduledTaskAction -Execute powershell.exe -Argument '-NoProfile -ExecutionPolicy Bypass -File C:\Users\dev\auto-clean.ps1'
$t = New-ScheduledTaskTrigger -Daily -At 4am
$s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -StartWhenAvailable
Register-ScheduledTask -TaskName 'Chartizer auto-clean' -Action $a -Trigger $t -Settings $s -User SYSTEM -RunLevel Highest -Force | Out-Null
EOF
  echo "windows: scheduled task daily at 04:00"
}

case ${1:-} in
  mac|linux|windows) "$1" ;;
  all) mac; linux; windows ;;
  remove) launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true; rm -f "$PLIST"; echo "mac: removed" ;;
  *) sed -n '2,10p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
esac
