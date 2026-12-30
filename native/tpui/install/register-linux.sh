apps=$1
desktop_id=turbopaseo.desktop
aliases=

# Read the current associations before refreshing the cache, which can change inferred defaults.
if command -v xdg-mime >/dev/null 2>&1; then
    for scheme in paseo tp; do
        mime=x-scheme-handler/$scheme
        if current=$(xdg-mime query default "$mime") &&
            { [ -z "$current" ] || [ "$current" = "$desktop_id" ]; }; then
            aliases="$aliases $mime"
        fi
    done
fi

update-desktop-database "$apps" 2>/dev/null || true
command -v xdg-mime >/dev/null 2>&1 || exit 0
mkdir -p "${XDG_CONFIG_HOME:-${HOME}/.config}" || exit 1
xdg-mime default "$desktop_id" x-scheme-handler/turbopaseo
for mime in $aliases; do
    xdg-mime default "$desktop_id" "$mime"
done
