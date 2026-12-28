#include <ghostty/vt.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
  GhosttyTerminal terminal;
  GhosttyRenderState render;
  GhosttyRenderStateRowIterator rows;
  GhosttyRenderStateRowCells cells;
} TpuiTerminal;

typedef void (*TpuiCellFn)(void *, uint16_t, uint16_t, uint32_t, uint32_t,
                           uint8_t, const uint8_t *, size_t);

void tpui_vt_free(TpuiTerminal *terminal) {
  if (!terminal) return;
  if (terminal->cells) ghostty_render_state_row_cells_free(terminal->cells);
  if (terminal->rows) ghostty_render_state_row_iterator_free(terminal->rows);
  if (terminal->render) ghostty_render_state_free(terminal->render);
  if (terminal->terminal) ghostty_terminal_free(terminal->terminal);
  free(terminal);
}

TpuiTerminal *tpui_vt_new(uint16_t cols, uint16_t rows) {
  TpuiTerminal *terminal = calloc(1, sizeof(*terminal));
  if (!terminal) return NULL;
  if (ghostty_terminal_new(NULL, &terminal->terminal, cols, rows) != GHOSTTY_SUCCESS ||
      ghostty_render_state_new(NULL, &terminal->render) != GHOSTTY_SUCCESS ||
      ghostty_render_state_row_iterator_new(NULL, &terminal->rows) != GHOSTTY_SUCCESS ||
      ghostty_render_state_row_cells_new(NULL, &terminal->cells) != GHOSTTY_SUCCESS) {
    tpui_vt_free(terminal);
    return NULL;
  }
  const size_t scrollback = 10000;
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &scrollback);
  return terminal;
}

static GhosttyColorRgb unpack(uint32_t color) {
  return (GhosttyColorRgb){.r = color >> 16, .g = color >> 8, .b = color};
}

void tpui_vt_set_colors(TpuiTerminal *terminal, uint32_t foreground, uint32_t background,
                        const uint32_t ansi[16]) {
  const GhosttyColorRgb fg = unpack(foreground), bg = unpack(background);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, &fg);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, &bg);
  GhosttyColorRgb palette[256];
  if (ghostty_terminal_get(terminal->terminal, GHOSTTY_TERMINAL_DATA_COLOR_PALETTE_DEFAULT,
                           palette) != GHOSTTY_SUCCESS) return;
  for (size_t i = 0; i < 16; i++) palette[i] = unpack(ansi[i]);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, palette);
}

void tpui_vt_write(TpuiTerminal *terminal, const uint8_t *bytes, size_t len) {
  ghostty_terminal_vt_write(terminal->terminal, bytes, len);
}

bool tpui_vt_resize(TpuiTerminal *terminal, uint16_t cols, uint16_t rows,
                    uint32_t cell_width, uint32_t cell_height) {
  return ghostty_terminal_resize(terminal->terminal, cols, rows, cell_width, cell_height) ==
         GHOSTTY_SUCCESS;
}

void tpui_vt_scroll(TpuiTerminal *terminal, int32_t delta) {
  GhosttyTerminalScrollViewport scroll = {
    .tag = GHOSTTY_SCROLL_VIEWPORT_DELTA,
    .value.delta = delta,
  };
  ghostty_terminal_scroll_viewport(terminal->terminal, scroll);
}

static uint32_t rgb(GhosttyColorRgb color) {
  return ((uint32_t)color.r << 16) | ((uint32_t)color.g << 8) | color.b;
}

bool tpui_vt_render(TpuiTerminal *terminal, TpuiCellFn cell, void *context,
                    uint32_t *background, int32_t *cursor_x, int32_t *cursor_y, uint8_t *cursor_style) {
  GhosttyRenderState render = terminal->render;
  if (ghostty_render_state_update(render, terminal->terminal) != GHOSTTY_SUCCESS) return false;
  GhosttyRenderStateColors colors = GHOSTTY_INIT_SIZED(GhosttyRenderStateColors);
  if (ghostty_render_state_get(render, GHOSTTY_RENDER_STATE_DATA_COLORS, &colors) != GHOSTTY_SUCCESS)
    return false;
  *background = rgb(colors.background);
  GhosttyRenderStateCursor cursor = GHOSTTY_INIT_SIZED(GhosttyRenderStateCursor);
  ghostty_render_state_get(render, GHOSTTY_RENDER_STATE_DATA_CURSOR, &cursor);
  *cursor_x = cursor.visible && cursor.viewport_has_value ? cursor.viewport_x : -1;
  *cursor_y = cursor.visible && cursor.viewport_has_value ? cursor.viewport_y : -1;
  *cursor_style = (uint8_t)cursor.visual_style;
  if (ghostty_render_state_get(render, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &terminal->rows) !=
      GHOSTTY_SUCCESS) return false;
  uint16_t y = 0;
  while (ghostty_render_state_row_iterator_next(terminal->rows)) {
    GhosttyRenderStateRowSelection selection = GHOSTTY_INIT_SIZED(GhosttyRenderStateRowSelection);
    bool selected = ghostty_render_state_row_get(
        terminal->rows, GHOSTTY_RENDER_STATE_ROW_DATA_SELECTION, &selection) == GHOSTTY_SUCCESS;
    if (ghostty_render_state_row_get(terminal->rows, GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                                     &terminal->cells) != GHOSTTY_SUCCESS) return false;
    uint16_t x = 0;
    while (ghostty_render_state_row_cells_next(terminal->cells)) {
      GhosttyStyle style = GHOSTTY_INIT_SIZED(GhosttyStyle);
      ghostty_render_state_row_cells_get(terminal->cells,
                                         GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE, &style);
      GhosttyColorRgb fg, bg;
      if (ghostty_render_state_row_cells_get(terminal->cells,
          GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR, &fg) != GHOSTTY_SUCCESS)
        fg = colors.foreground;
      if (ghostty_render_state_row_cells_get(terminal->cells,
          GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR, &bg) != GHOSTTY_SUCCESS)
        bg = colors.background;
      uint8_t flags = (style.underline ? 1 : 0) | (style.strikethrough ? 2 : 0) |
                      (style.bold ? 4 : 0) | (style.italic ? 8 : 0) | (style.faint ? 16 : 0) |
                      ((selected && x >= selection.start_x && x <= selection.end_x) ? 32 : 0);
      uint8_t text[64];
      GhosttyBuffer buffer = {.ptr = text, .cap = sizeof(text)};
      uint8_t *allocated = NULL;
      if (!style.invisible &&
          ghostty_render_state_row_cells_get(terminal->cells,
              GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8, &buffer) == GHOSTTY_OUT_OF_SPACE) {
        allocated = malloc(buffer.len);
        if (allocated) {
          buffer.ptr = allocated;
          buffer.cap = buffer.len;
          ghostty_render_state_row_cells_get(terminal->cells,
              GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8, &buffer);
        } else {
          buffer.len = 0;
        }
      }
      cell(context, x++, y, rgb(style.inverse ? bg : fg), rgb(style.inverse ? fg : bg),
           flags, buffer.ptr, buffer.len);
      free(allocated);
    }
    y++;
  }
  return true;
}

bool tpui_vt_select(TpuiTerminal *terminal, uint16_t x1, uint16_t y1, uint16_t x2, uint16_t y2) {
  GhosttySelection selection = GHOSTTY_INIT_SIZED(GhosttySelection);
  GhosttyPoint start = {.tag = GHOSTTY_POINT_TAG_VIEWPORT, .value.coordinate = {.x = x1, .y = y1}};
  GhosttyPoint end = {.tag = GHOSTTY_POINT_TAG_VIEWPORT, .value.coordinate = {.x = x2, .y = y2}};
  if (ghostty_terminal_grid_ref(terminal->terminal, start, &selection.start) != GHOSTTY_SUCCESS ||
      ghostty_terminal_grid_ref(terminal->terminal, end, &selection.end) != GHOSTTY_SUCCESS)
    return false;
  return ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_SELECTION, &selection) ==
         GHOSTTY_SUCCESS;
}

void tpui_vt_clear_selection(TpuiTerminal *terminal) {
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_SELECTION, NULL);
}

bool tpui_vt_copy(TpuiTerminal *terminal, GhosttyWriter writer) {
  GhosttyTerminalSelectionFormatOptions options =
      GHOSTTY_INIT_SIZED(GhosttyTerminalSelectionFormatOptions);
  options.emit = GHOSTTY_FORMATTER_FORMAT_PLAIN;
  options.trim = true;
  options.unwrap = true;
  uint8_t *data;
  size_t length;
  if (ghostty_terminal_selection_format_alloc(terminal->terminal, NULL, options, &data, &length) !=
      GHOSTTY_SUCCESS) return false;
  bool ok = length == 0 || writer.write(writer.userdata, data, length);
  ghostty_free(NULL, data, length);
  return ok;
}

typedef struct {
  const uint8_t *text;
  size_t length;
  GhosttyWriter output;
  bool ok;
} TpuiPaste;

static bool paste_read(void *context, GhosttyString mime, GhosttyWriter writer) {
  (void)mime;
  TpuiPaste *paste = context;
  return writer.write(writer.userdata, paste->text, paste->length);
}

static void paste_write(GhosttyTerminal terminal, void *context, const uint8_t *text, size_t length) {
  (void)terminal;
  TpuiPaste *paste = context;
  if (paste->ok) paste->ok = paste->output.write(paste->output.userdata, text, length);
}

bool tpui_vt_paste(TpuiTerminal *terminal, const uint8_t *text, size_t length, GhosttyWriter output) {
  TpuiPaste context = {.text = text, .length = length, .output = output, .ok = true};
  const GhosttyString mime = {.ptr = (const uint8_t *)"text/plain", .len = 10};
  GhosttyPaste paste = GHOSTTY_INIT_SIZED(GhosttyPaste);
  paste.source = GHOSTTY_PASTE_SOURCE_CLIPBOARD;
  paste.mimes = &mime;
  paste.mimes_len = 1;
  paste.reader = (GhosttyMimeReader){.read = paste_read, .userdata = &context};
  // TPUI receives this only from an explicit paste action.
  paste.allow_unsafe = true;
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_USERDATA, &context);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_WRITE_PTY, (const void *)paste_write);
  bool written = false;
  GhosttyResult result = ghostty_terminal_paste(terminal->terminal, &paste, &written);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_WRITE_PTY, NULL);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_USERDATA, NULL);
  return result == GHOSTTY_SUCCESS && written && context.ok;
}

// Who takes the wheel and the buttons: 0 the shell's scrollback, 1 a full-screen program that
// scrolls with arrow keys, 2 a program that tracks the mouse.
uint8_t tpui_vt_pointer(TpuiTerminal *terminal) {
  bool tracking = false;
  ghostty_terminal_get(terminal->terminal, GHOSTTY_TERMINAL_DATA_MOUSE_TRACKING, &tracking);
  if (tracking) return 2;
  GhosttyTerminalScreen screen = GHOSTTY_TERMINAL_SCREEN_PRIMARY;
  ghostty_terminal_get(terminal->terminal, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &screen);
  return screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE ? 1 : 0;
}

size_t tpui_vt_mouse(TpuiTerminal *terminal, uint8_t action, uint8_t button, uint8_t mods,
                     uint16_t x, uint16_t y, uint16_t cols, uint16_t rows, char *out, size_t cap) {
  GhosttyMouseEvent event;
  GhosttyMouseEncoder encoder;
  if (ghostty_mouse_event_new(NULL, &event) != GHOSTTY_SUCCESS) return 0;
  size_t length = 0;
  if (ghostty_mouse_encoder_new(NULL, &encoder) == GHOSTTY_SUCCESS) {
    // The caller counts in cells, so any cell size does.
    GhosttyMouseEncoderSize size = GHOSTTY_INIT_SIZED(GhosttyMouseEncoderSize);
    size.cell_width = 8;
    size.cell_height = 16;
    size.screen_width = cols * size.cell_width;
    size.screen_height = rows * size.cell_height;
    const bool held = button != GHOSTTY_MOUSE_BUTTON_UNKNOWN && action != GHOSTTY_MOUSE_ACTION_RELEASE;
    ghostty_mouse_encoder_setopt_from_terminal(encoder, terminal->terminal);
    ghostty_mouse_encoder_setopt(encoder, GHOSTTY_MOUSE_ENCODER_OPT_SIZE, &size);
    ghostty_mouse_encoder_setopt(encoder, GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED, &held);
    ghostty_mouse_event_set_action(event, action);
    if (button == GHOSTTY_MOUSE_BUTTON_UNKNOWN) ghostty_mouse_event_clear_button(event);
    else ghostty_mouse_event_set_button(event, button);
    ghostty_mouse_event_set_mods(event, mods);
    ghostty_mouse_event_set_position(event, (GhosttyMousePosition){
      .x = x * size.cell_width + size.cell_width / 2.0f,
      .y = y * size.cell_height + size.cell_height / 2.0f,
    });
    if (ghostty_mouse_encoder_encode(encoder, event, out, cap, &length) != GHOSTTY_SUCCESS) length = 0;
    ghostty_mouse_encoder_free(encoder);
  }
  ghostty_mouse_event_free(event);
  return length;
}

size_t tpui_vt_key(TpuiTerminal *terminal, uint8_t key, uint8_t mods, bool repeat, char *out, size_t cap) {
  static const GhosttyKey special[] = {
    GHOSTTY_KEY_ENTER, GHOSTTY_KEY_BACKSPACE, GHOSTTY_KEY_TAB, GHOSTTY_KEY_ESCAPE,
    GHOSTTY_KEY_ARROW_UP, GHOSTTY_KEY_ARROW_DOWN, GHOSTTY_KEY_ARROW_LEFT, GHOSTTY_KEY_ARROW_RIGHT,
    GHOSTTY_KEY_HOME, GHOSTTY_KEY_END, GHOSTTY_KEY_PAGE_UP, GHOSTTY_KEY_PAGE_DOWN,
    GHOSTTY_KEY_INSERT, GHOSTTY_KEY_DELETE, GHOSTTY_KEY_SPACE,
  };
  GhosttyKey code;
  uint32_t unshifted = 0;
  if (key < sizeof(special) / sizeof(*special)) {
    code = special[key];
    if (code == GHOSTTY_KEY_SPACE) unshifted = ' ';
  } else if (key >= 'a' && key <= 'z') {
    code = GHOSTTY_KEY_A + (key - 'a');
    unshifted = key;
  } else if (key >= '0' && key <= '9') {
    code = GHOSTTY_KEY_DIGIT_0 + (key - '0');
    unshifted = key;
  } else if (key >= 16 && key < 28) {
    code = GHOSTTY_KEY_F1 + (key - 16);
  } else {
    return 0;
  }
  GhosttyKeyEvent event;
  GhosttyKeyEncoder encoder;
  if (ghostty_key_event_new(NULL, &event) != GHOSTTY_SUCCESS) return 0;
  size_t length = 0;
  if (ghostty_key_encoder_new(NULL, &encoder) == GHOSTTY_SUCCESS) {
    ghostty_key_encoder_setopt_from_terminal(encoder, terminal->terminal);
    ghostty_key_event_set_key(event, code);
    ghostty_key_event_set_unshifted_codepoint(event, unshifted);
    ghostty_key_event_set_mods(event, mods);
    ghostty_key_event_set_action(event, repeat ? GHOSTTY_KEY_ACTION_REPEAT : GHOSTTY_KEY_ACTION_PRESS);
    if (ghostty_key_encoder_encode(encoder, event, out, cap, &length) != GHOSTTY_SUCCESS) length = 0;
    ghostty_key_encoder_free(encoder);
  }
  ghostty_key_event_free(event);
  return length;
}
