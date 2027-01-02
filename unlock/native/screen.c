// Draws without a desktop or a graphics driver of its own: into memory, and from there to every connected
// screen through the kernel's basic display interface.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <ft2build.h>
#include FT_FREETYPE_H
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>
#include <xf86drm.h>
#include <xf86drmMode.h>

#define CARDS 8
#define SCREENS 8

// How a panel is mounted, in the numbers of the kernel's "panel orientation".
enum { UPRIGHT, UPSIDE_DOWN, LEFT_UP, RIGHT_UP };

struct screen {
    int card;
    uint32_t crtc, connector, buffer, handle, pitch;
    drmModeModeInfo mode;
    uint64_t size;
    uint8_t *pixels;
    int turn;
    bool inside;
};

static int cards[CARDS], card_count;
static struct screen screens[SCREENS];
static int screen_count, mounted;
static uint32_t *canvas;
static int width, height;

static int seen_width(const struct screen *s) { return s->turn >= LEFT_UP ? s->mode.vdisplay : s->mode.hdisplay; }
static int seen_height(const struct screen *s) { return s->turn >= LEFT_UP ? s->mode.hdisplay : s->mode.vdisplay; }

void blood_unlock_screen_close(void) {
    for (int i = 0; i < screen_count; i++) {
        struct screen *s = &screens[i];
        // What was typed may have been shown.
        memset(s->pixels, 0, s->size);
        drmModeDirtyFB(s->card, s->buffer, NULL, 0);
        munmap(s->pixels, s->size);
        drmModeRmFB(s->card, s->buffer);
        drmModeDestroyDumbBuffer(s->card, s->handle);
    }
    for (int i = 0; i < card_count; i++) close(cards[i]);
    if (canvas) explicit_bzero(canvas, (size_t)width * height * 4);
    free(canvas);
    canvas = NULL;
    screen_count = card_count = 0;
}

static int turn_of(int card, const drmModeConnector *c) {
    int turn = UPRIGHT;
    for (int i = 0; i < c->count_props; i++) {
        drmModePropertyRes *p = drmModeGetProperty(card, c->props[i]);
        if (p && !strcmp(p->name, "panel orientation") && c->prop_values[i] <= RIGHT_UP) turn = (int)c->prop_values[i];
        drmModeFreeProperty(p);
    }
    return turn;
}

// A CRTC feeds one screen. Returns one that no other screen here has, or 0.
static uint32_t free_crtc(int card, const drmModeRes *res, const drmModeConnector *c) {
    for (int e = 0; e < c->count_encoders; e++) {
        drmModeEncoder *enc = drmModeGetEncoder(card, c->encoders[e]);
        uint32_t possible = enc ? enc->possible_crtcs : 0;
        drmModeFreeEncoder(enc);
        for (int i = 0; i < res->count_crtcs; i++) {
            bool taken = !(possible >> i & 1);
            for (int s = 0; s < screen_count; s++) taken |= screens[s].card == card && screens[s].crtc == res->crtcs[i];
            if (!taken) return res->crtcs[i];
        }
    }
    return 0;
}

static bool add_screen(int card, const drmModeRes *res, const drmModeConnector *c) {
    struct screen s = {.card = card, .connector = c->connector_id, .crtc = free_crtc(card, res, c), .mode = c->modes[0]};
    if (!s.crtc) return false;
    for (int i = c->count_modes - 1; i >= 0; i--)
        if (c->modes[i].type & DRM_MODE_TYPE_PREFERRED) s.mode = c->modes[i];
    uint64_t offset;
    if (drmModeCreateDumbBuffer(card, s.mode.hdisplay, s.mode.vdisplay, 32, 0, &s.handle, &s.pitch, &s.size)) return false;
    if (drmModeAddFB(card, s.mode.hdisplay, s.mode.vdisplay, 24, 32, s.pitch, s.handle, &s.buffer)) goto no_buffer;
    if (drmModeMapDumbBuffer(card, s.handle, &offset)) goto no_pixels;
    s.pixels = mmap(NULL, s.size, PROT_READ | PROT_WRITE, MAP_SHARED, card, (off_t)offset);
    if (s.pixels == MAP_FAILED) goto no_pixels;
    memset(s.pixels, 0, s.size);
    if (drmModeSetCrtc(card, s.crtc, s.buffer, 0, 0, &s.connector, 1, &s.mode)) {
        munmap(s.pixels, s.size);
        goto no_pixels;
    }
    s.turn = turn_of(card, c);
    s.inside = c->connector_type == DRM_MODE_CONNECTOR_eDP || c->connector_type == DRM_MODE_CONNECTOR_LVDS ||
               c->connector_type == DRM_MODE_CONNECTOR_DSI;
    screens[screen_count++] = s;
    return true;
no_pixels:
    drmModeRmFB(card, s.buffer);
no_buffer:
    drmModeDestroyDumbBuffer(card, s.handle);
    return false;
}

// Takes every connected screen. `size` gets the width and height to draw in, which are those of the built-in
// screen if there is one. False if there's no screen yet.
bool blood_unlock_screen_open(int32_t *size, size_t count) {
    blood_unlock_screen_close();
    if (count != 2) return false;
    for (int n = 0; n < CARDS; n++) {
        char path[32];
        snprintf(path, sizeof path, "/dev/dri/card%d", n);
        int card = open(path, O_RDWR | O_CLOEXEC);
        if (card < 0) continue;
        cards[card_count++] = card;
        drmModeRes *res = drmModeGetResources(card);
        for (int i = 0; res && i < res->count_connectors && screen_count < SCREENS; i++) {
            drmModeConnector *c = drmModeGetConnector(card, res->connectors[i]);
            if (c && c->connection == DRM_MODE_CONNECTED && c->count_modes > 0) add_screen(card, res, c);
            drmModeFreeConnector(c);
        }
        drmModeFreeResources(res);
    }
    if (!screen_count) return false;
    int main = 0;
    for (int i = screen_count - 1; i >= 0; i--) if (screens[i].inside) main = i;
    mounted = screens[main].turn;
    width = size[0] = seen_width(&screens[main]);
    height = size[1] = seen_height(&screens[main]);
    canvas = calloc((size_t)width * height, 4);
    return canvas != NULL;
}

// Shows what was drawn. Other screens get it as large as it fits. False if a screen is gone, as when the real
// graphics driver replaces the one from startup.
bool blood_unlock_screen_show(void) {
    bool all = canvas != NULL;
    for (int i = 0; i < screen_count; i++) {
        struct screen *s = &screens[i];
        int w = seen_width(s), h = seen_height(s), pw = s->mode.hdisplay, ph = s->mode.vdisplay;
        bool same = w == width && h == height;
        float scale = fminf((float)w / width, (float)h / height);
        int left = (int)((w - width * scale) / 2), top = (int)((h - height * scale) / 2);
        for (int py = 0; py < ph; py++) {
            uint32_t *row = (uint32_t *)(s->pixels + (size_t)py * s->pitch);
            if (same && s->turn == UPRIGHT) {
                memcpy(row, canvas + (size_t)py * width, (size_t)width * 4);
                continue;
            }
            for (int px = 0; px < pw; px++) {
                int x = px, y = py;
                if (s->turn == UPSIDE_DOWN) x = pw - 1 - px, y = ph - 1 - py;
                if (s->turn == LEFT_UP) x = ph - 1 - py, y = px;
                if (s->turn == RIGHT_UP) x = py, y = pw - 1 - px;
                if (!same) {
                    x = x < left ? -1 : (int)((x - left) / scale);
                    y = y < top ? -1 : (int)((y - top) / scale);
                }
                row[px] = x < 0 || y < 0 || x >= width || y >= height ? 0 : canvas[(size_t)y * width + x];
            }
        }
        // Some drivers show it without this, and say that they can't do it.
        if (drmModeDirtyFB(s->card, s->buffer, NULL, 0) && (errno == ENODEV || errno == EACCES)) all = false;
    }
    return all;
}

// A touch in shares of the panel, as a place in the drawing. Touchscreens don't know how their panel is mounted.
void blood_unlock_screen_turn(float u, float v, float *out, size_t count) {
    if (count != 2) return;
    float x = u, y = v;
    if (mounted == UPSIDE_DOWN) x = 1 - u, y = 1 - v;
    if (mounted == LEFT_UP) x = 1 - v, y = u;
    if (mounted == RIGHT_UP) x = v, y = 1 - u;
    out[0] = x * width;
    out[1] = y * height;
}

static void blend(int x, int y, uint32_t color, float share) {
    if (x < 0 || y < 0 || x >= width || y >= height || share <= 0) return;
    uint32_t *at = &canvas[(size_t)y * width + x], old = *at, new = 0;
    if (share > 1) share = 1;
    for (int shift = 0; shift < 24; shift += 8) {
        float a = old >> shift & 0xFF, b = color >> shift & 0xFF;
        new |= (uint32_t)(a + (b - a) * share + .5f) << shift;
    }
    *at = new;
}

void blood_unlock_box(float x, float y, float w, float h, float round, uint32_t color) {
    if (!canvas) return;
    int right = (int)fminf(ceilf(x + w), width), bottom = (int)fminf(ceilf(y + h), height);
    for (int py = (int)fmaxf(floorf(y), 0); py < bottom; py++) {
        // Most of a box is away from its edges, and needs no more than the color.
        bool middle = py >= y + round && py + 1 <= y + h - round, inside = py >= y + 1 && py + 1 <= y + h - 1;
        float edge = middle ? 1 : fmaxf(round, 1);
        int from = (int)fmaxf(ceilf(x + edge), 0), to = inside ? (int)fminf(floorf(x + w - edge), width) : 0;
        for (int px = (int)fmaxf(floorf(x), 0); px < right; px++) {
            if (px == from && to > from) {
                while (px < to) canvas[(size_t)py * width + px++] = color;
                if (px >= right) break;
            }
            // How far outside the box, with its corners rounded off.
            float dx = fabsf(px + .5f - x - w / 2) - w / 2 + round, dy = fabsf(py + .5f - y - h / 2) - h / 2 + round;
            float away = hypotf(fmaxf(dx, 0), fmaxf(dy, 0)) + fminf(fmaxf(dx, dy), 0) - round;
            if (away <= -.5f) canvas[(size_t)py * width + px] = color;
            else blend(px, py, color, .5f - away);
        }
    }
}

void blood_unlock_line(float x1, float y1, float x2, float y2, float thick, uint32_t color) {
    if (!canvas) return;
    float r = thick / 2, dx = x2 - x1, dy = y2 - y1, length = dx * dx + dy * dy;
    for (int py = (int)floorf(fminf(y1, y2) - r); py <= (int)ceilf(fmaxf(y1, y2) + r); py++) {
        for (int px = (int)floorf(fminf(x1, x2) - r); px <= (int)ceilf(fmaxf(x1, x2) + r); px++) {
            float ax = px + .5f - x1, ay = py + .5f - y1;
            float along = length > 0 ? fminf(fmaxf((ax * dx + ay * dy) / length, 0), 1) : 0;
            blend(px, py, color, r + .5f - hypotf(ax - along * dx, ay - along * dy));
        }
    }
}

static FT_Library library;
static FT_Face face;

bool blood_unlock_font(const uint8_t *path, size_t size) {
    char file[256];
    if (size >= sizeof file) return false;
    memcpy(file, path, size);
    file[size] = 0;
    return !FT_Init_FreeType(&library) && !FT_New_Face(library, file, 0, &face);
}

// Draws text from `x`, with its line on `y`. Returns how wide it is. Without `draw` it only measures.
float blood_unlock_text(const uint32_t *text, size_t count, float x, float y, float size, uint32_t color, bool draw) {
    if (!face || FT_Set_Char_Size(face, 0, (FT_F26Dot6)(size * 64), 72, 72)) return 0;
    float start = x;
    for (size_t i = 0; i < count; i++) {
        if (FT_Load_Char(face, text[i], draw && canvas ? FT_LOAD_RENDER : FT_LOAD_DEFAULT)) continue;
        FT_GlyphSlot g = face->glyph;
        if (draw && canvas) {
            for (unsigned row = 0; row < g->bitmap.rows; row++)
                for (unsigned col = 0; col < g->bitmap.width; col++)
                    blend((int)x + g->bitmap_left + (int)col, (int)y - g->bitmap_top + (int)row, color,
                          g->bitmap.buffer[(int)row * g->bitmap.pitch + (int)col] / 255.f);
        }
        x += g->advance.x / 64.f;
    }
    return x - start;
}
