// Release each non-NULL result once with tpui_free.
char * _Nullable tpui_exchange(const char * _Nonnull action, const char * _Nonnull arg, const char * _Nonnull extra);
void tpui_free(char * _Nonnull snapshot);
