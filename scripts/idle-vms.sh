#!/bin/bash
# Shuts down a test VM nobody has used for an hour, so a forgotten one doesn't keep 6 GB or more of the Mac's memory.
# Run every ten minutes by a LaunchAgent (scripts/auto-clean-install.sh mac sets it up), or by hand:
#   scripts/idle-vms.sh [--dry-run]     --dry-run says what each VM looks like now and changes nothing
# A VM counts as in use when any of these holds, and also when it can't be asked:
#   - it used more than CHARTIZER_VM_IDLE_CPU percent of one core since the last look (default 15)
#   - an SSH connection to it is open, or UTM is the app in front on the Mac
#   - inside it: a build tool, a system update, a PowerShell script on the Windows desktop (the interactive checks), or a
#     Chartizer started less than 3 hours ago (the checks start a new one per screen; an older one was left open)
# After CHARTIZER_VM_IDLE_MIN minutes (default 60) without any of them it is shut down from inside, as from its own menu.
# validate-local.sh starts a stopped VM by itself. To keep one up: touch ~/.config/chartizer-vms/keep-running
set -uo pipefail
DRY=0; [[ ${1:-} == --dry-run ]] && DRY=1
IDLE_MIN=${CHARTIZER_VM_IDLE_MIN:-60}; IDLE_CPU=${CHARTIZER_VM_IDLE_CPU:-15}
STATE=~/Library/Caches/chartizer-idle-vms; mkdir -p "$STATE"
KEEP=~/.config/chartizer-vms/keep-running
UTMCTL=$(command -v utmctl || echo /Applications/UTM.app/Contents/MacOS/utmctl); [[ -x $UTMCTL ]] || exit 0
SSH=(ssh -n -o BatchMode=yes -o ConnectTimeout=8 -o ServerAliveInterval=5 -o ServerAliveCountMax=3)
log() { echo "$(date '+%F %T') $*"; }

cpu_seconds() { ps -o time= -p "$1" | awk -F: '{s=0; for (i=1;i<=NF;i++) s=s*60+$i; printf "%d", s}'; }

WINDOWS_QUERY=$(cat <<'PS'
$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
Get-Process | Where-Object {
  $_.Name -match '^(cargo|rustc|link|cl|MSBuild|dotnet|TiWorker|robocopy|tar)$' -or
  ($_.Name -match '^(powershell|pwsh)$' -and $_.SessionId -ne 0) -or
  ($_.Name -match '^Chartizer' -and $_.StartTime -gt (Get-Date).AddHours(-3))
} | ForEach-Object Name | Sort-Object -Unique
'ok'
PS
)

# What is running inside: names of the processes that mean "in use", empty if none. Fails if the VM doesn't answer.
inside() { # linux|windows, ssh host
  if [[ $1 == linux ]]; then
    "${SSH[@]}" "$2" 'ps -eo etimes=,comm= | awk '\''$2 ~ /^(cargo|rustc|cc1|cc1plus|ld|lld|mold|make|ninja|apt|apt-get|dpkg|unattended-upgr|rsync|tar)$/ || ($2 ~ /^chartizer/ && $1 < 10800) {print $2}'\'' | sort -u | tr "\n" " "; echo ok'
  else
    # Encoded, so that the VM's login shell (PowerShell) doesn't expand it first. Any error: no "ok", so in use.
    "${SSH[@]}" "$2" "powershell -NoProfile -OutputFormat Text -EncodedCommand $(iconv -t UTF-16LE <<<"$WINDOWS_QUERY" | base64 | tr -d '\n')" 2>/dev/null \
      | tr -d '\r' | tr '\n' ' '
  fi
}

look() { # linux|windows, VM name, ssh host
  local kind=$1 name=$2 host=$3 f=$STATE/$1 pid now cpu why="" ip in_
  if ! "$UTMCTL" status "$name" 2>/dev/null | grep -q started; then rm -f "$f"; return; fi
  # Windows also has a QEMULauncher for its TPM (swtpm), which never uses any CPU: not that one.
  pid=$(ps -axo pid=,args= | awk -v k="$kind" '/QEMULauncher .*qemu-aarch64/ && tolower($0) ~ ("chartizer " k) {print $1; exit}')
  [[ -n $pid ]] || { log "$name: runs, but its process wasn't found; left alone"; rm -f "$f"; return; }
  now=$(date +%s); cpu=$(cpu_seconds "$pid")
  local ppid_=0 pnow=0 pcpu=0 since=$now
  [[ -f $f ]] && read -r ppid_ pnow pcpu since < "$f"
  # A new VM process, or the Mac slept in between (no look for half an hour): start counting again.
  if [[ $ppid_ != "$pid" ]] || ((now - pnow > 1800)); then why="first look"
  elif ((now > pnow)) && (( (cpu - pcpu) * 100 / (now - pnow) > IDLE_CPU )); then why="CPU $(( (cpu - pcpu) * 100 / (now - pnow) ))%"
  fi
  if [[ -z $why || $DRY == 1 ]]; then
    ip=$(dscacheutil -q host -a name "$("${SSH[@]}" -G "$host" 2>/dev/null | awk '$1 == "hostname" {print $2}')" | awk '$1 == "ip_address:" {print $2; exit}')
    if [[ -e $KEEP ]]; then why="$why keep-running is set"
    elif [[ $(lsappinfo info -only bundleid "$(lsappinfo front)" 2>/dev/null) == *com.utmapp.UTM* ]]; then why="$why UTM is in front"
    elif [[ -n $ip ]] && lsof -nP -a -c ssh -iTCP@"$ip":22 -sTCP:ESTABLISHED >/dev/null 2>&1; then why="$why SSH connection open"
    elif ! in_=$(inside "$kind" "$host") || [[ $in_ != *ok* ]]; then why="$why it didn't answer"
    else in_=${in_%ok*}; [[ -n ${in_// /} ]] && why="$why running: $in_"
    fi
  fi
  [[ -n $why ]] && since=$now
  if ((DRY)); then log "$name: ${why:-idle for $(( (now - since) / 60 )) min}"; return; fi
  echo "$pid $now $cpu $since" > "$f"
  (( now - since >= IDLE_MIN * 60 )) || return 0
  log "$name: idle for $(( (now - since) / 60 )) min, shutting it down"
  if [[ $kind == linux ]]; then "${SSH[@]}" "$host" 'sudo -n systemctl poweroff'; else "${SSH[@]}" "$host" 'shutdown /s /f /t 0'; fi
  rm -f "$f"
}

look linux "${CHARTIZER_LINUX_VM:-Chartizer Linux (Ubuntu 24.04)}" "${CHARTIZER_LINUX_SSH:-chartizer-linux}"
look windows "${CHARTIZER_WINDOWS_VM:-Chartizer Windows (11 ARM)}" "${CHARTIZER_WINDOWS_SSH:-chartizer-win}"
exit 0
