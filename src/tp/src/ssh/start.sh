set -e
PATH="$HOME/.local/bin:/usr/local/bin:$PATH"
if command -v tp >/dev/null 2>&1; then
  tp start
elif command -v paseo-tp >/dev/null 2>&1; then
  paseo-tp daemon start
elif command -v paseo >/dev/null 2>&1; then
  paseo daemon start
else
  echo "paseo-tp was not found after install" >&2
  exit 1
fi
