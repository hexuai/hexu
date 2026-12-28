#include <ghostty/vt.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
  GhosttyTerminal terminal;
  GhosttyRenderState render;
  GhosttyRenderStateRowIterator rows;
  GhosttyRenderStateRowCells cells;
  GhosttyRenderStateImageIterator images;
} TpuiTerminal;

typedef void (*TpuiCellFn)(void *, uint16_t, uint16_t, uint32_t, uint32_t,
                           uint8_t, const uint8_t *, size_t);

typedef void (*TpuiImagePlacementFn)(void *, uint32_t, uint64_t, uint8_t, int32_t,
                                     int32_t, int32_t, uint32_t, uint32_t,
                                     uint32_t, uint32_t, uint32_t, uint32_t,
                                     uint32_t, uint32_t);

typedef void (*TpuiImagePixelsFn)(void *, uint32_t, uint32_t, uint8_t,
                                  const uint8_t *, size_t);

typedef uint8_t *(*TpuiAllocFn)(void *, size_t);
typedef bool (*TpuiPngDecodeFn)(const uint8_t *, size_t, uint32_t *, uint32_t *,
                                void *, TpuiAllocFn, uint8_t **, size_t *);

static TpuiPngDecodeFn g_png_decoder = NULL;

static uint8_t *tpui_ghostty_alloc(void *ctx, size_t len) {
  return (uint8_t *)ghostty_alloc((const GhosttyAllocator *)ctx, len);
}

static bool tpui_sys_decode_png(void *userdata, const GhosttyAllocator *allocator,
                                const uint8_t *data, size_t data_len,
                                GhosttySysImage *out) {
  (void)userdata;
  if (!g_png_decoder) return false;
  uint32_t width = 0, height = 0;
  uint8_t *pixels = NULL;
  size_t pixels_len = 0;
  if (!g_png_decoder(data, data_len, &width, &height, (void *)allocator,
                     tpui_ghostty_alloc, &pixels, &pixels_len) || !pixels) {
    return false;
  }
  out->width = width;
  out->height = height;
  out->data = pixels;
  out->data_len = pixels_len;
  return true;
}

void tpui_vt_set_png_decoder(TpuiPngDecodeFn decoder) {
  g_png_decoder = decoder;
  ghostty_sys_set(GHOSTTY_SYS_OPT_DECODE_PNG, decoder ? (const void *)tpui_sys_decode_png : NULL);
}

void tpui_vt_free(TpuiTerminal *terminal) {
  if (!terminal) return;
  if (terminal->images) ghostty_render_state_image_iterator_free(terminal->images);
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
      ghostty_render_state_row_cells_new(NULL, &terminal->cells) != GHOSTTY_SUCCESS ||
      ghostty_render_state_image_iterator_new(NULL, &terminal->images) != GHOSTTY_SUCCESS) {
    tpui_vt_free(terminal);
    return NULL;
  }
  const size_t scrollback = 10000;
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, &scrollback);
  // Default cell pixel dimensions so Kitty graphics placements compute geometry before the first resize.
  ghostty_terminal_resize(terminal->terminal, cols, rows, 8, 16);
  const uint64_t kitty_storage_limit = 64ULL * 1024ULL * 1024ULL;
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT,
                       &kitty_storage_limit);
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

static void kitty_reply_write(GhosttyTerminal terminal, void *context,
                              const uint8_t *data, size_t len) {
  (void)terminal;
  GhosttyWriter *reply = context;
  // Forward only Kitty graphics APC replies (ESC _ G ...); the daemon's headless VT already
  // answers DA1, DSR, OSC 10/11/12, DECRQM, and Kitty keyboard queries.
  if (len >= 3 && data[0] == 0x1b && data[1] == '_' && data[2] == 'G') {
    reply->write(reply->userdata, data, len);
  }
}

void tpui_vt_write(TpuiTerminal *terminal, const uint8_t *bytes, size_t len) {
  ghostty_terminal_vt_write(terminal->terminal, bytes, len);
}

void tpui_vt_write_live(TpuiTerminal *terminal, const uint8_t *bytes, size_t len,
                        GhosttyWriter reply) {
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_USERDATA, &reply);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_WRITE_PTY,
                       (const void *)kitty_reply_write);
  ghostty_terminal_vt_write(terminal->terminal, bytes, len);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_WRITE_PTY, NULL);
  ghostty_terminal_set(terminal->terminal, GHOSTTY_TERMINAL_OPT_USERDATA, NULL);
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

int64_t tpui_vt_tick_animations(TpuiTerminal *terminal, uint64_t now_ms) {
  GhosttyKittyGraphics graphics = NULL;
  if (ghostty_terminal_get(terminal->terminal, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS,
                           &graphics) != GHOSTTY_SUCCESS || !graphics) {
    return -1;
  }
  uint64_t next_ms = 0;
  if (ghostty_kitty_graphics_animation_tick(graphics, now_ms, &next_ms) != GHOSTTY_SUCCESS) {
    return -1;
  }
  uint64_t delay_ms = next_ms > now_ms ? next_ms - now_ms : 0;
  if (delay_ms < 8) delay_ms = 8;
  return (int64_t)delay_ms;
}

bool tpui_vt_kitty_image(TpuiTerminal *terminal, uint32_t image_id,
                         TpuiImagePixelsFn visit, void *context) {
  GhosttyKittyGraphics graphics = NULL;
  if (ghostty_terminal_get(terminal->terminal, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS,
                           &graphics) != GHOSTTY_SUCCESS || !graphics) {
    return false;
  }
  GhosttyKittyGraphicsImage image = ghostty_kitty_graphics_image(graphics, image_id);
  if (!image) return false;
  uint32_t width = 0, height = 0;
  GhosttyKittyImageFormat format = 0;
  const uint8_t *pixels = NULL;
  size_t data_len = 0;
  GhosttyKittyGraphicsImageData keys[] = {
    GHOSTTY_KITTY_IMAGE_DATA_WIDTH,
    GHOSTTY_KITTY_IMAGE_DATA_HEIGHT,
    GHOSTTY_KITTY_IMAGE_DATA_FORMAT,
    GHOSTTY_KITTY_IMAGE_DATA_DATA_PTR,
    GHOSTTY_KITTY_IMAGE_DATA_DATA_LEN,
  };
  void *values[] = { &width, &height, &format, &pixels, &data_len };
  if (ghostty_kitty_graphics_image_get_multi(image, 5, keys, values, NULL) != GHOSTTY_SUCCESS ||
      !pixels || width == 0 || height == 0) {
    return false;
  }
  visit(context, width, height, (uint8_t)format, pixels, data_len);
  return true;
}

static uint32_t rgb(GhosttyColorRgb color) {
  return ((uint32_t)color.r << 16) | ((uint32_t)color.g << 8) | color.b;
}

bool tpui_vt_render(TpuiTerminal *terminal, TpuiCellFn cell, void *cell_context,
                    TpuiImagePlacementFn image_fn, void *image_context,
                    uint32_t *background, int32_t *cursor_x, int32_t *cursor_y,
                    uint8_t *cursor_style, uint64_t *kitty_storage_gen) {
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
  if (kitty_storage_gen) {
    *kitty_storage_gen = 0;
    GhosttyKittyGraphics graphics = NULL;
    if (ghostty_terminal_get(terminal->terminal, GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS,
                             &graphics) == GHOSTTY_SUCCESS && graphics) {
      ghostty_kitty_graphics_get(graphics, GHOSTTY_KITTY_GRAPHICS_DATA_GENERATION,
                                 kitty_storage_gen);
    }
  }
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
      // Kitty Unicode placeholder (U+10EEEE = F4 8E BB AE): rendered by the image list, not as text.
      if (buffer.len >= 4 && buffer.ptr[0] == 0xF4 && buffer.ptr[1] == 0x8E &&
          buffer.ptr[2] == 0xBB && buffer.ptr[3] == 0xAE) {
        buffer.len = 0;
      }
      cell(cell_context, x++, y, rgb(style.inverse ? bg : fg), rgb(style.inverse ? fg : bg),
           flags, buffer.ptr, buffer.len);
      free(allocated);
    }
    y++;
  }
  if (image_fn &&
      ghostty_render_state_get(render, GHOSTTY_RENDER_STATE_DATA_IMAGE_ITERATOR,
                               &terminal->images) == GHOSTTY_SUCCESS) {
    while (ghostty_render_state_image_iterator_next(terminal->images)) {
      GhosttyImageProtocol protocol = 0;
      if (ghostty_render_state_image_get(terminal->images,
          GHOSTTY_RENDER_STATE_IMAGE_DATA_PROTOCOL, &protocol) != GHOSTTY_SUCCESS ||
          protocol != GHOSTTY_IMAGE_PROTOCOL_KITTY) {
        continue;
      }
      uint32_t image_id = 0, offset_x = 0, offset_y = 0, width = 0, height = 0;
      uint32_t src_x = 0, src_y = 0, src_w = 0, src_h = 0;
      uint64_t generation = 0;
      int32_t col = 0, row = 0, z = 0;
      GhosttyRenderStateImageLayer layer = 0;
      GhosttyRenderStateImageData keys[] = {
        GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_ID,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_GENERATION,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_LAYER,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_Z,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_COL,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_ROW,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_X,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_Y,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_WIDTH,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_HEIGHT,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_X,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_Y,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_WIDTH,
        GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_HEIGHT,
      };
      void *values[] = {
        &image_id, &generation, &layer, &z, &col, &row,
        &offset_x, &offset_y, &width, &height,
        &src_x, &src_y, &src_w, &src_h,
      };
      if (ghostty_render_state_image_get_multi(terminal->images, 14, keys, values, NULL) ==
          GHOSTTY_SUCCESS && width > 0 && height > 0 && src_w > 0 && src_h > 0) {
        image_fn(image_context, image_id, generation, (uint8_t)layer, z,
                 col, row, offset_x, offset_y, width, height, src_x, src_y, src_w, src_h);
      }
    }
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

uint8_t tpui_vt_kitty_flags(TpuiTerminal *terminal) {
  GhosttyKittyKeyFlags flags = 0;
  ghostty_terminal_get(terminal->terminal, GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS, &flags);
  return flags;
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

static GhosttyKey map_key(uint16_t key) {
  static const GhosttyKey table[] = {
    [0] = GHOSTTY_KEY_UNIDENTIFIED,
    [1] = GHOSTTY_KEY_ENTER,
    [2] = GHOSTTY_KEY_BACKSPACE,
    [3] = GHOSTTY_KEY_TAB,
    [4] = GHOSTTY_KEY_ESCAPE,
    [5] = GHOSTTY_KEY_ARROW_UP,
    [6] = GHOSTTY_KEY_ARROW_DOWN,
    [7] = GHOSTTY_KEY_ARROW_LEFT,
    [8] = GHOSTTY_KEY_ARROW_RIGHT,
    [9] = GHOSTTY_KEY_HOME,
    [10] = GHOSTTY_KEY_END,
    [11] = GHOSTTY_KEY_PAGE_UP,
    [12] = GHOSTTY_KEY_PAGE_DOWN,
    [13] = GHOSTTY_KEY_INSERT,
    [14] = GHOSTTY_KEY_DELETE,
    [15] = GHOSTTY_KEY_SPACE,
    [16] = GHOSTTY_KEY_BACKQUOTE,
    [17] = GHOSTTY_KEY_MINUS,
    [18] = GHOSTTY_KEY_EQUAL,
    [19] = GHOSTTY_KEY_BRACKET_LEFT,
    [20] = GHOSTTY_KEY_BRACKET_RIGHT,
    [21] = GHOSTTY_KEY_BACKSLASH,
    [22] = GHOSTTY_KEY_SEMICOLON,
    [23] = GHOSTTY_KEY_QUOTE,
    [24] = GHOSTTY_KEY_COMMA,
    [25] = GHOSTTY_KEY_PERIOD,
    [26] = GHOSTTY_KEY_SLASH,
    [27] = GHOSTTY_KEY_INTL_BACKSLASH,
    [28] = GHOSTTY_KEY_SHIFT_LEFT,
    [29] = GHOSTTY_KEY_SHIFT_RIGHT,
    [30] = GHOSTTY_KEY_CONTROL_LEFT,
    [31] = GHOSTTY_KEY_CONTROL_RIGHT,
    [32] = GHOSTTY_KEY_ALT_LEFT,
    [33] = GHOSTTY_KEY_ALT_RIGHT,
    [34] = GHOSTTY_KEY_META_LEFT,
    [35] = GHOSTTY_KEY_META_RIGHT,
    [36] = GHOSTTY_KEY_CAPS_LOCK,
    [37] = GHOSTTY_KEY_NUM_LOCK,
    [38] = GHOSTTY_KEY_SCROLL_LOCK,
    [39] = GHOSTTY_KEY_PRINT_SCREEN,
    [40] = GHOSTTY_KEY_PAUSE,
    [41] = GHOSTTY_KEY_CONTEXT_MENU,
  };
  if (key < sizeof(table) / sizeof(*table)) return table[key];
  if (key >= 64 && key < 90) return GHOSTTY_KEY_A + (key - 64);
  if (key >= 96 && key < 106) return GHOSTTY_KEY_DIGIT_0 + (key - 96);
  if (key >= 112 && key < 137) return GHOSTTY_KEY_F1 + (key - 112);
  return GHOSTTY_KEY_UNIDENTIFIED;
}

bool tpui_vt_key(TpuiTerminal *terminal, uint16_t key, uint8_t action, uint16_t mods,
                 uint16_t consumed_mods, uint32_t unshifted, const uint8_t *utf8, size_t utf8_len,
                 GhosttyWriter output) {
  GhosttyKeyEvent event;
  GhosttyKeyEncoder encoder;
  if (ghostty_key_event_new(NULL, &event) != GHOSTTY_SUCCESS) return false;
  bool ok = false;
  if (ghostty_key_encoder_new(NULL, &encoder) == GHOSTTY_SUCCESS) {
    ghostty_key_encoder_setopt_from_terminal(encoder, terminal->terminal);
    if ((consumed_mods & GHOSTTY_MODS_ALT) == 0) {
      const GhosttyOptionAsAlt option_as_alt = GHOSTTY_OPTION_AS_ALT_TRUE;
      ghostty_key_encoder_setopt(encoder, GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT,
                                 &option_as_alt);
    }
    ghostty_key_event_set_key(event, map_key(key));
    ghostty_key_event_set_action(event, (GhosttyKeyAction)action);
    ghostty_key_event_set_mods(event, mods);
    ghostty_key_event_set_consumed_mods(event, consumed_mods);
    ghostty_key_event_set_unshifted_codepoint(event, unshifted);
    if (utf8 && utf8_len > 0) {
      ghostty_key_event_set_utf8(event, (const char *)utf8, utf8_len);
    }
    char buf[128];
    size_t length = 0;
    GhosttyResult res = ghostty_key_encoder_encode(encoder, event, buf, sizeof(buf), &length);
    if (res == GHOSTTY_SUCCESS) {
      ok = length == 0 || output.write(output.userdata, (const uint8_t *)buf, length);
    } else if (res == GHOSTTY_OUT_OF_SPACE && length > 0) {
      char *allocated = malloc(length);
      if (allocated) {
        size_t written = 0;
        if (ghostty_key_encoder_encode(encoder, event, allocated, length, &written) ==
            GHOSTTY_SUCCESS) {
          ok = written == 0 || output.write(output.userdata, (const uint8_t *)allocated, written);
        }
        free(allocated);
      }
    }
    ghostty_key_encoder_free(encoder);
  }
  ghostty_key_event_free(event);
  return ok;
}
