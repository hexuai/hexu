# The desktop entry must already be published before refreshing the MIME cache.
apps=$1
desktop_id=turbopaseo.desktop

update-desktop-database "$apps" 2>/dev/null || true
command -v xdg-mime >/dev/null 2>&1 || exit 0
mkdir -p "${XDG_CONFIG_HOME:-${HOME}/.config}" || exit 1
xdg-mime default "$desktop_id" x-scheme-handler/turbopaseo
for scheme in paseo tp; do
    mime=x-scheme-handler/$scheme
    if current=$(xdg-mime query default "$mime") &&
        { [ -z "$current" ] || [ "$current" = "$desktop_id" ]; }; then
        xdg-mime default "$desktop_id" "$mime"
    fi
done
