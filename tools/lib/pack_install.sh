here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
entries="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
entry="$entries/$program.desktop"
if [[ "${1:-}" == --remove ]]; then
  rm -f "$entry"
  echo "removed $entry"
  exit 0
fi
quoted="$here/$program"
for sign in '\' '"' '`' '$'; do
  quoted="${quoted//"$sign"/\\$sign}"
done
quoted="${quoted//\\/\\\\}"
mkdir -p "$entries"
cat >"$entry" <<ENTRY
[Desktop Entry]
Type=Application
Name=$title
Exec="${quoted//%/%%}"
Path=$here
Icon=$here/icon.png
StartupWMClass=$program
Categories=Game;
ENTRY
echo "$title is in the menu, remove it with: install.sh --remove"
