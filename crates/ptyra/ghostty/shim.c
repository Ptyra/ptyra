// The emulator (M33): a flat C face over libghostty-vt vt-1.0.2 for src/ghostty.rs.
// C handles every struct layout, so the Rust side declares only these functions.

#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <ghostty/vt.h>

typedef struct {
  GhosttyTerminal term;
  GhosttyRenderState render;
  GhosttyRenderStateRowIterator iter;
  uint8_t *replies;
  size_t replies_len;
  size_t replies_cap;
  int progress_state;
  int progress_value;
  // -1 unknown, 0 light, 1 dark. Unknown leaves DSR 996 unanswered.
  int appearance;
  // A saved look owns the default colors. Appearance then leaves them alone.
  int themed;
} Ts;

static void on_write(GhosttyTerminal t, void *user, const uint8_t *data, size_t len) {
  (void)t;
  Ts *ts = user;
  // ponytail: replies are tiny; 64 KiB unread is a program flooding queries, drop the rest.
  if (ts->replies_len + len > 65536) return;
  if (ts->replies_len + len > ts->replies_cap) {
    size_t cap = ts->replies_cap ? ts->replies_cap * 2 : 256;
    while (cap < ts->replies_len + len) cap *= 2;
    uint8_t *grown = realloc(ts->replies, cap);
    if (!grown) return;
    ts->replies = grown;
    ts->replies_cap = cap;
  }
  memcpy(ts->replies + ts->replies_len, data, len);
  ts->replies_len += len;
}

static void on_progress(GhosttyTerminal t, void *user, const GhosttyTerminalProgressReport *report) {
  (void)t;
  Ts *ts = user;
  ts->progress_state = (int)report->state;
  ts->progress_value = report->progress;
}

static bool on_scheme(GhosttyTerminal t, void *user, GhosttyColorScheme *out) {
  (void)t;
  Ts *ts = user;
  if (ts->appearance < 0) return false;
  *out = ts->appearance ? GHOSTTY_COLOR_SCHEME_DARK : GHOSTTY_COLOR_SCHEME_LIGHT;
  return true;
}

void ts_set_appearance(Ts *ts, int appearance);
void ts_set_colors(Ts *ts, const uint8_t *rgb);

Ts *ts_new(uint16_t cols, uint16_t rows) {
  Ts *ts = calloc(1, sizeof(Ts));
  if (!ts) return NULL;
  ts->appearance = -1;
  ts->themed = 0;
  if (ghostty_terminal_new(NULL, &ts->term, cols, rows) != GHOSTTY_SUCCESS) {
    free(ts);
    return NULL;
  }
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_USERDATA, ts);
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_WRITE_PTY, (const void *)on_write);
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_PROGRESS_REPORT, (const void *)on_progress);
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_SCHEME, (const void *)on_scheme);
  size_t history = 4 << 20;
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, &history);
  // The server palette, which answers OSC 10, 11, and 12 (PRD section 10, M33).
  // Unknown appearance is the dark palette.
  ts_set_appearance(ts, -1);
  // Mode 2027 on from the start, as Ghostty does. This goes to the emulator only.
  static const uint8_t clusters[] = "\x1b[?2027h";
  ghostty_terminal_vt_write(ts->term, clusters, sizeof clusters - 1);
  return ts;
}

void ts_free(Ts *ts) {
  if (ts->iter) ghostty_render_state_row_iterator_free(ts->iter);
  if (ts->render) ghostty_render_state_free(ts->render);
  ghostty_terminal_free(ts->term);
  free(ts->replies);
  free(ts);
}

// Reflows the primary screen. Prompt rows the shell will redraw (from 133;A) are
// cleared, so a resize at the prompt leaves one prompt (M34). Pixel sizes are unknown.
bool ts_resize(Ts *ts, uint16_t cols, uint16_t rows) {
  return ghostty_terminal_resize(ts->term, cols, rows, 0, 0) == GHOSTTY_SUCCESS;
}

void ts_feed(Ts *ts, const uint8_t *bytes, size_t len) { ghostty_terminal_vt_write(ts->term, bytes, len); }

size_t ts_take_replies(Ts *ts, uint8_t *out, size_t cap) {
  size_t len = ts->replies_len < cap ? ts->replies_len : cap;
  memcpy(out, ts->replies, len);
  memmove(ts->replies, ts->replies + len, ts->replies_len - len);
  ts->replies_len -= len;
  return len;
}

size_t ts_scrollback_rows(Ts *ts) {
  size_t rows = 0;
  ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS, &rows);
  return rows;
}

bool ts_alternate(Ts *ts) {
  GhosttyTerminalScreen screen = GHOSTTY_TERMINAL_SCREEN_PRIMARY;
  ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &screen);
  return screen != GHOSTTY_TERMINAL_SCREEN_PRIMARY;
}

bool ts_mouse_tracking(Ts *ts) {
  bool on = false;
  ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_MOUSE_TRACKING, &on);
  return on;
}

// One mouse event over a cell, in the tracking mode and format the program chose. Writes
// nothing when the program did not ask for that event.
// ponytail: cells count as 1x1 pixels, so mode 1016 gets cell positions. Pass real cell
// sizes when the server knows them.
size_t ts_mouse(Ts *ts, int action, int button, uint16_t mods, uint16_t row, uint16_t col, uint16_t rows, uint16_t cols,
                char *out, size_t cap) {
  GhosttyMouseEncoder encoder = NULL;
  GhosttyMouseEvent event = NULL;
  size_t written = 0;
  if (ghostty_mouse_encoder_new(NULL, &encoder) == GHOSTTY_SUCCESS &&
      ghostty_mouse_event_new(NULL, &event) == GHOSTTY_SUCCESS) {
    GhosttyMouseEncoderSize size = {
        .size = sizeof size, .screen_width = cols, .screen_height = rows, .cell_width = 1, .cell_height = 1};
    ghostty_mouse_encoder_set_from_terminal(encoder, ts->term);
    ghostty_mouse_encoder_set(encoder, GHOSTTY_MOUSE_ENCODER_OPT_SIZE, &size);
    // Every motion ptyra sends is a drag.
    bool pressed = action != GHOSTTY_MOUSE_ACTION_RELEASE;
    ghostty_mouse_encoder_set(encoder, GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED, &pressed);
    ghostty_mouse_event_set_action(event, (GhosttyMouseAction)action);
    ghostty_mouse_event_set_button(event, (GhosttyMouseButton)button);
    ghostty_mouse_event_set_mods(event, mods);
    ghostty_mouse_event_set_position(event, (GhosttyMousePosition){.x = col, .y = row});
    if (ghostty_mouse_encoder_encode(encoder, event, out, cap, &written) != GHOSTTY_SUCCESS) written = 0;
  }
  ghostty_mouse_event_free(event);
  ghostty_mouse_encoder_free(encoder);
  return written;
}

void ts_cursor(Ts *ts, uint16_t *row, uint16_t *col) {
  uint16_t x = 0, y = 0;
  ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_CURSOR_X, &x);
  ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_CURSOR_Y, &y);
  *row = y;
  *col = x;
}

// The cursor's shape (DECSCUSR) as of the last ts_dirty_rows.
int ts_cursor_style(Ts *ts) {
  GhosttyCursorStyle style = GHOSTTY_CURSOR_STYLE_BLOCK;
  if (ts->render) ghostty_render_state_get(ts->render, GHOSTTY_RENDER_STATE_DATA_CURSOR_VISUAL_STYLE, &style);
  return (int)style;
}

// A DEC private mode: 1 set, 0 reset, -1 unknown to the emulator.
int ts_mode(Ts *ts, uint16_t mode) {
  GhosttyTerminalModeConfig config = {.mode = ghostty_mode_new(mode, false), .value = false};
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_MODE, &config) != GHOSTTY_SUCCESS) return -1;
  return config.value ? 1 : 0;
}

int ts_mouse_shape(Ts *ts) {
  GhosttyMouseShape shape = 0;
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_MOUSE_SHAPE, &shape) != GHOSTTY_SUCCESS) return -1;
  return (int)shape;
}

int ts_kitty_flags(Ts *ts) {
  uint8_t flags = 0;
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS, &flags) != GHOSTTY_SUCCESS)
    return -1;
  return flags;
}

void ts_progress(Ts *ts, int *state, int *value) {
  *state = ts->progress_state;
  *value = ts->progress_value;
}

// The size owner's appearance (M33) also picks the default colors (M35): light is
// #1c1c1c on #f7f7f7, dark and unknown are #d8d8d8 on #1c1c1c.
void ts_set_appearance(Ts *ts, int appearance) {
  ts->appearance = appearance;
  if (ts->themed) return;
  GhosttyColorRgb dark = {0xd8, 0xd8, 0xd8}, ink = {0x1c, 0x1c, 0x1c}, paper = {0xf7, 0xf7, 0xf7};
  bool light = appearance == 0;
  GhosttyColorRgb *fg = light ? &ink : &dark, *bg = light ? &paper : &ink;
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, fg);
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, bg);
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, fg);
}

// `rgb` is foreground, background, cursor, then 16 colors, or NULL for today's.
// Entries 16 to 255 come from the emulator's built-in default palette. OSC 4, 10,
// 11, and 12 overrides stay until the program resets them.
void ts_set_colors(Ts *ts, const uint8_t *rgb) {
  if (!rgb) {
    ts->themed = 0;
    ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, NULL);
    ts_set_appearance(ts, ts->appearance);
    return;
  }
  ts->themed = 1;
  GhosttyColorRgb palette[256];
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_COLOR_PALETTE_DEFAULT, palette) != GHOSTTY_SUCCESS)
    return;
  for (int i = 0; i < 16; i++) {
    palette[i].r = rgb[9 + i * 3];
    palette[i].g = rgb[10 + i * 3];
    palette[i].b = rgb[11 + i * 3];
  }
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, palette);
  GhosttyColorRgb fg = {rgb[0], rgb[1], rgb[2]};
  GhosttyColorRgb bg = {rgb[3], rgb[4], rgb[5]};
  GhosttyColorRgb cursor = {rgb[6], rgb[7], rgb[8]};
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, &fg);
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, &bg);
  ghostty_terminal_set(ts->term, GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, &cursor);
}

// Current foreground, background, and cursor, 9 bytes.
bool ts_colors(Ts *ts, uint8_t *out) {
  GhosttyColorRgb fg, bg, cursor;
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_COLOR_FOREGROUND, &fg) != GHOSTTY_SUCCESS)
    return false;
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_COLOR_BACKGROUND, &bg) != GHOSTTY_SUCCESS)
    return false;
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_COLOR_CURSOR, &cursor) != GHOSTTY_SUCCESS)
    return false;
  out[0] = fg.r;
  out[1] = fg.g;
  out[2] = fg.b;
  out[3] = bg.r;
  out[4] = bg.g;
  out[5] = bg.b;
  out[6] = cursor.r;
  out[7] = cursor.g;
  out[8] = cursor.b;
  return true;
}

static int color_of(GhosttyStyleColor color, uint8_t *rgb) {
  if (color.tag == GHOSTTY_STYLE_COLOR_RGB) {
    rgb[0] = color.value.rgb.r;
    rgb[1] = color.value.rgb.g;
    rgb[2] = color.value.rgb.b;
  } else if (color.tag == GHOSTTY_STYLE_COLOR_PALETTE) {
    rgb[0] = color.value.palette;
  }
  return color.tag;
}

// Style IDs are local to a page. Compare them only within one row.
bool ts_style_ids(Ts *ts, uint32_t y, uint16_t cols, uint16_t *ids) {
  GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_SCREEN, .value = {.coordinate = {.y = y}}};
  GhosttyGridRef ref = {0};
  GhosttyRow row;
  bool styled = false;
  if (ghostty_terminal_grid_ref(ts->term, point, &ref) != GHOSTTY_SUCCESS ||
      ghostty_grid_ref_row(&ref, &row) != GHOSTTY_SUCCESS ||
      ghostty_row_get(row, GHOSTTY_ROW_DATA_STYLED, &styled) != GHOSTTY_SUCCESS || !styled)
    return false;
  for (uint16_t x = 0; x < cols; x++) {
    point.value.coordinate.x = x;
    GhosttyCell cell;
    if (ghostty_terminal_grid_ref(ts->term, point, &ref) != GHOSTTY_SUCCESS ||
        ghostty_grid_ref_cell(&ref, &cell) != GHOSTTY_SUCCESS ||
        ghostty_cell_get(cell, GHOSTTY_CELL_DATA_STYLE_ID, &ids[x]) != GHOSTTY_SUCCESS)
      return false;
  }
  return true;
}

// One cell. Returns the number of code points written to `cps`, or -1.
// flags: GHOSTTY_STYLE_FLAG_* bits (bold, italic, faint, blink, inverse, invisible,
// strike, overline). underline: 0 none, 1 single, 2 double, 3 curly, 4 dotted, 5 dashed.
// fg_tag and ul_tag: 0 default, 1 palette (index in rgb[0]), 2 rgb.
int ts_cell(Ts *ts, bool history, uint32_t row, uint16_t col, uint32_t *cps, size_t cap, int *width, int *flags,
            int *underline, int *fg_tag, uint8_t *fg, int *bg_tag, uint8_t *bg, int *ul_tag,
            uint8_t *ul, uint8_t *link,
            size_t link_cap, size_t *link_len) {
  GhosttyPoint point = {.tag = history ? GHOSTTY_POINT_TAG_SCREEN : GHOSTTY_POINT_TAG_ACTIVE,
                        .value = {.coordinate = {.x = col, .y = row}}};
  GhosttyGridRef ref = {0};
  if (ghostty_terminal_grid_ref(ts->term, point, &ref) != GHOSTTY_SUCCESS) return -1;
  GhosttyCell cell;
  if (ghostty_grid_ref_cell(&ref, &cell) != GHOSTTY_SUCCESS) return -1;
  GhosttyCellWide wide = GHOSTTY_CELL_WIDE_NARROW;
  ghostty_cell_get(cell, GHOSTTY_CELL_DATA_WIDE, &wide);
  *width = wide == GHOSTTY_CELL_WIDE_WIDE ? 2 : (wide == GHOSTTY_CELL_WIDE_SPACER_TAIL ? 0 : 1);
  size_t written = 0;
  if (ghostty_grid_ref_graphemes(&ref, cps, cap, &written) != GHOSTTY_SUCCESS) written = 0;
  *link_len = 0;
  if (ghostty_grid_ref_hyperlink_uri(&ref, link, link_cap, link_len) != GHOSTTY_SUCCESS) *link_len = 0;
  GhosttyStyle style = {0};
  *flags = 0;
  *underline = 0;
  *fg_tag = 0;
  *bg_tag = 0;
  *ul_tag = 0;
  if (ghostty_grid_ref_style(&ref, &style) == GHOSTTY_SUCCESS) {
    *flags = style.flags;
    *underline = GHOSTTY_STYLE_UNDERLINE(style);
    *fg_tag = color_of(style.fg_color, fg);
    *bg_tag = color_of(style.bg_color, bg);
    *ul_tag = color_of(style.underline_color, ul);
  }
  return (int)written;
}

// The current 256-color palette, as set by the program (OSC 4) or the defaults.
bool ts_palette(Ts *ts, uint8_t *out) {
  GhosttyColorRgb palette[256];
  if (ghostty_terminal_get(ts->term, GHOSTTY_TERMINAL_DATA_COLOR_PALETTE, palette) != GHOSTTY_SUCCESS)
    return false;
  for (int i = 0; i < 256; i++) {
    out[i * 3] = palette[i].r;
    out[i * 3 + 1] = palette[i].g;
    out[i * 3 + 2] = palette[i].b;
  }
  return true;
}

// Logical text: soft wraps joined, trailing blanks trimmed. Free with ts_free_text.
bool ts_prompt_row(Ts *ts, uint32_t y) {
  GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_SCREEN, .value = {.coordinate = {.x = 0, .y = y}}};
  GhosttyGridRef ref = {0};
  GhosttyRow row;
  GhosttyRowSemanticPrompt prompt;
  return ghostty_terminal_grid_ref(ts->term, point, &ref) == GHOSTTY_SUCCESS &&
         ghostty_grid_ref_row(&ref, &row) == GHOSTTY_SUCCESS &&
         ghostty_row_get(row, GHOSTTY_ROW_DATA_SEMANTIC_PROMPT, &prompt) == GHOSTTY_SUCCESS &&
         prompt == GHOSTTY_ROW_SEMANTIC_PROMPT;
}

int ts_logical_text(Ts *ts, bool unwrap, uint8_t **out, size_t *len) {
  GhosttyFormatter formatter;
  if (ghostty_formatter_terminal_new(NULL, &formatter, ts->term) != GHOSTTY_SUCCESS) return -1;
  GhosttyFormatterFormat emit = GHOSTTY_FORMATTER_FORMAT_PLAIN;
  bool on = true;
  ghostty_formatter_set(formatter, GHOSTTY_FORMATTER_OPT_EMIT, &emit);
  ghostty_formatter_set(formatter, GHOSTTY_FORMATTER_OPT_UNWRAP, &unwrap);
  ghostty_formatter_set(formatter, GHOSTTY_FORMATTER_OPT_TRIM, &on);
  GhosttyResult result = ghostty_formatter_format_alloc(formatter, NULL, out, len);
  ghostty_formatter_free(formatter);
  return result == GHOSTTY_SUCCESS ? 0 : -1;
}

void ts_free_text(uint8_t *text, size_t len) { ghostty_free(NULL, text, len); }

// An anchor that follows scrolling (M30 images).
void *ts_track(Ts *ts, uint16_t row, uint16_t col) {
  GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_ACTIVE, .value = {.coordinate = {.x = col, .y = row}}};
  GhosttyTrackedGridRef ref;
  if (ghostty_terminal_grid_ref_track(ts->term, point, &ref) != GHOSTTY_SUCCESS) return NULL;
  return (void *)ref;
}

// The tracked cell's row on the active screen, or -1 once it left it.
int ts_tracked_row(void *ref) {
  GhosttyPointCoordinate at;
  if (!ghostty_tracked_grid_ref_has_value((GhosttyTrackedGridRef)ref)) return -1;
  if (ghostty_tracked_grid_ref_point((GhosttyTrackedGridRef)ref, GHOSTTY_POINT_TAG_ACTIVE, &at) != GHOSTTY_SUCCESS)
    return -1;
  return (int)at.y;
}

void ts_untrack(void *ref) { ghostty_tracked_grid_ref_free((GhosttyTrackedGridRef)ref); }

// One consumer per terminal. Rust shares the resulting rows across clients.
bool ts_dirty_rows(Ts *ts, uint8_t *dirty, size_t rows) {
  if (!ts->render && ghostty_render_state_new(NULL, &ts->render) != GHOSTTY_SUCCESS) return false;
  if (!ts->iter && ghostty_render_state_row_iterator_new(NULL, &ts->iter) != GHOSTTY_SUCCESS) return false;
  if (ghostty_render_state_update(ts->render, ts->term) != GHOSTTY_SUCCESS ||
      ghostty_render_state_get(ts->render, GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR, &ts->iter) != GHOSTTY_SUCCESS)
    return false;
  uint16_t y;
  while (ghostty_render_state_row_iterator_next_dirty(ts->iter, &y)) {
    if (y < rows) dirty[y] = 1;
  }
  return ghostty_render_state_clean(ts->render) == GHOSTTY_SUCCESS;
}
