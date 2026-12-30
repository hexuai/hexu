# The desktop entry must already be published before refreshing the MIME cache.
apps=$1
desktop_id=turbopaseo.desktop

update-desktop-database "$apps" 2>/dev/null || true
xdg-mime default "$desktop_id" x-scheme-handler/turbopaseo
for scheme in paseo tp; do
    mime=x-scheme-handler/$scheme
    if current=$(xdg-mime query default "$mime") &&
        { [ -z "$current" ] || [ "$current" = "$desktop_id" ]; }; then
        xdg-mime default "$desktop_id" "$mime"
    fi
done
