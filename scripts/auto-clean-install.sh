#!/bin/bash
# Sets up the automatic cleanup (scripts/auto-clean.sh, scripts/auto-clean.ps1) on each machine. Run from the Mac:
#   scripts/auto-clean-install.sh mac       a LaunchAgent running auto-clean.sh every two hours
#                                           (log: ~/Library/Logs/chartizer-auto-clean.log), and one running idle-vms.sh
#                                           every ten minutes (log: ~/Library/Logs/chartizer-idle-vms.log)
#   scripts/auto-clean-install.sh linux     in the Linux VM (ssh chartizer-linux): a cron job every two hours and a
#                                           daily fstrim, so the VM's disk file on the Mac shrinks after deletions
#   scripts/auto-clean-install.sh windows   in the Windows VM (ssh chartizer-win): a daily scheduled task
#   scripts/auto-clean-install.sh all       all three
#   scripts/auto-clean-install.sh remove    takes the Mac's LaunchAgents away again
# Running it again replaces what it set up before.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd -P)
agent() { # label, script, seconds between runs
  local label=$1 plist=~/Library/LaunchAgents/$1.plist log=$HOME/Library/Logs/${1#local.}.log
  log=${log/chartizer./chartizer-}
  mkdir -p ~/Library/LaunchAgents ~/Library/Logs
  cat > "$plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key><array><string>/bin/bash</string><string>$HERE/$2</string></array>
  <key>EnvironmentVariables</key><dict><key>PATH</key><string>/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin</string></dict>
  <key>StartInterval</key><integer>$3</integer>
  <key>LowPriorityIO</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>$log</string>
  <key>StandardErrorPath</key><string>$log</string>
</dict></plist>
PLIST
  launchctl bootout "gui/$(id -u)/$label" 2>/dev/null || true
  launchctl bootstrap "gui/$(id -u)" "$plist"
  echo "mac: $label runs every $(( $3 / 60 )) minutes"
}

mac() {
  agent local.chartizer.auto-clean auto-clean.sh 7200
  agent local.chartizer.idle-vms idle-vms.sh 600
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
  remove)
    for l in local.chartizer.auto-clean local.chartizer.idle-vms; do
      launchctl bootout "gui/$(id -u)/$l" 2>/dev/null || true; rm -f ~/Library/LaunchAgents/$l.plist
    done
    echo "mac: removed" ;;
  *) sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
esac
