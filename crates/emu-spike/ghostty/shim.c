// M32: a flat C face over libghostty-vt vt-1.0.2, one function per Probe question.
// Built only with the `ghostty` feature. Grading stays in Rust (src/probe.rs).

#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <ghostty/vt.h>

typedef struct {
  GhosttyTerminal term;
  uint8_t replies[4096];
  size_t replies_len;
  int status_state;
  int status_progress;
} Shim;

static void on_write(GhosttyTerminal t, void *user, const uint8_t *data, size_t len) {
  (void)t;
  Shim *shim = user;
  size_t room = sizeof(shim->replies) - shim->replies_len;
  if (len > room) len = room;
  memcpy(shim->replies + shim->replies_len, data, len);
  shim->replies_len += len;
}

// OSC 9;4. State 1 is GHOSTTY_TERMINAL_PROGRESS_STATE_SET, as in the ConEmu sequence.
static void on_progress(GhosttyTerminal t, void *user, const GhosttyTerminalProgressReport *report) {
  (void)t;
  Shim *shim = user;
  shim->status_state = (int)report->state;
  shim->status_progress = report->progress;
}

// The embedder answers from its palette and its appearance, as for alacritty.
static bool on_scheme(GhosttyTerminal t, void *user, GhosttyColorScheme *out) {
  (void)t;
  (void)user;
  *out = GHOSTTY_COLOR_SCHEME_DARK;
  return true;
}

Shim *shim_new(uint16_t cols, uint16_t rows) {
  Shim *shim = calloc(1, sizeof(Shim));
  shim->status_state = -1;
  if (ghostty_terminal_new(NULL, &shim->term, cols, rows) != GHOSTTY_SUCCESS) {
    free(shim);
    return NULL;
  }
  ghostty_terminal_set(shim->term, GHOSTTY_TERMINAL_OPT_USERDATA, shim);
  ghostty_terminal_set(shim->term, GHOSTTY_TERMINAL_OPT_WRITE_PTY, (const void *)on_write);
  ghostty_terminal_set(shim->term, GHOSTTY_TERMINAL_OPT_PROGRESS_REPORT, (const void *)on_progress);
  ghostty_terminal_set(shim->term, GHOSTTY_TERMINAL_OPT_COLOR_SCHEME, (const void *)on_scheme);
  GhosttyColorRgb color = {1, 2, 3};
  ghostty_terminal_set(shim->term, GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND, &color);
  ghostty_terminal_set(shim->term, GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND, &color);
  ghostty_terminal_set(shim->term, GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, &color);
  return shim;
}

void shim_free(Shim *shim) {
  ghostty_terminal_free(shim->term);
  free(shim);
}

void shim_feed(Shim *shim, const uint8_t *bytes, size_t len) {
  ghostty_terminal_vt_write(shim->term, bytes, len);
}

size_t shim_replies(Shim *shim, uint8_t *out, size_t cap) {
  size_t len = shim->replies_len < cap ? shim->replies_len : cap;
  memcpy(out, shim->replies, len);
  shim->replies_len = 0;
  return len;
}

bool shim_alternate(Shim *shim) {
  GhosttyTerminalScreen screen = GHOSTTY_TERMINAL_SCREEN_PRIMARY;
  ghostty_terminal_get(shim->term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &screen);
  return screen != GHOSTTY_TERMINAL_SCREEN_PRIMARY;
}

int shim_mode(Shim *shim, uint16_t mode) {
  GhosttyTerminalModeConfig config = {.mode = ghostty_mode_new(mode, false), .value = false};
  if (ghostty_terminal_get(shim->term, GHOSTTY_TERMINAL_DATA_MODE, &config) != GHOSTTY_SUCCESS)
    return -1;
  return config.value ? 1 : 0;
}

int shim_mouse_shape(Shim *shim) {
  GhosttyMouseShape shape = 0;
  if (ghostty_terminal_get(shim->term, GHOSTTY_TERMINAL_DATA_MOUSE_SHAPE, &shape) != GHOSTTY_SUCCESS)
    return -1;
  return (int)shape;
}

void shim_status(Shim *shim, int *state, int *progress) {
  *state = shim->status_state;
  *progress = shim->status_progress;
}

// One cell: UTF-32 cluster, width (0 spacer, 1, 2), link, underline color.
// Returns the number of code points, or -1 when the cell cannot be read.
int shim_cell(Shim *shim, uint16_t row, uint16_t col, uint32_t *cps, size_t cap, int *width,
              uint8_t *link, size_t link_cap, size_t *link_len, int *ul_tag, uint8_t *ul_rgb) {
  GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_ACTIVE,
                        .value = {.coordinate = {.x = col, .y = row}}};
  GhosttyGridRef ref = {0};
  if (ghostty_terminal_grid_ref(shim->term, point, &ref) != GHOSTTY_SUCCESS) return -1;
  GhosttyCell cell;
  if (ghostty_grid_ref_cell(&ref, &cell) != GHOSTTY_SUCCESS) return -1;
  GhosttyCellWide wide = GHOSTTY_CELL_WIDE_NARROW;
  ghostty_cell_get(cell, GHOSTTY_CELL_DATA_WIDE, &wide);
  *width = wide == GHOSTTY_CELL_WIDE_WIDE ? 2 : (wide == GHOSTTY_CELL_WIDE_SPACER_TAIL ? 0 : 1);
  size_t written = 0;
  if (ghostty_grid_ref_graphemes(&ref, cps, cap, &written) != GHOSTTY_SUCCESS) written = 0;
  *link_len = 0;
  ghostty_grid_ref_hyperlink_uri(&ref, link, link_cap, link_len);
  GhosttyStyle style = {0};
  *ul_tag = 0;
  if (ghostty_grid_ref_style(&ref, &style) == GHOSTTY_SUCCESS) {
    *ul_tag = style.underline_color.tag;
    if (style.underline_color.tag == GHOSTTY_STYLE_COLOR_RGB) {
      ul_rgb[0] = style.underline_color.value.rgb.r;
      ul_rgb[1] = style.underline_color.value.rgb.g;
      ul_rgb[2] = style.underline_color.value.rgb.b;
    }
  }
  return (int)written;
}

// Rule 4: an anchor that follows scrolling (what M30 counts scrolls for).
// Tracks the cell at `row`, feeds `bytes`, and returns the tracked cell's active row,
// or -1 once it has left the active area.
int shim_track_row(Shim *shim, uint16_t row, const uint8_t *bytes, size_t len) {
  GhosttyPoint point = {.tag = GHOSTTY_POINT_TAG_ACTIVE, .value = {.coordinate = {.x = 0, .y = row}}};
  GhosttyTrackedGridRef ref;
  if (ghostty_terminal_grid_ref_track(shim->term, point, &ref) != GHOSTTY_SUCCESS) return -2;
  ghostty_terminal_vt_write(shim->term, bytes, len);
  int out = -1;
  GhosttyPointCoordinate at;
  if (ghostty_tracked_grid_ref_has_value(ref) &&
      ghostty_tracked_grid_ref_point(ref, GHOSTTY_POINT_TAG_ACTIVE, &at) == GHOSTTY_SUCCESS)
    out = (int)at.y;
  ghostty_tracked_grid_ref_free(ref);
  return out;
}
