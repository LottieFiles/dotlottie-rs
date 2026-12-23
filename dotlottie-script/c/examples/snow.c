/* Snow at night, in C and with no library. See ../../README.md for how to compile it. */
#include "../dotlottie_script.h"

#define FLAKES 320
#define HILLS 3
#define COUNT(list) (sizeof(list) / sizeof *(list))

typedef struct {
  dl_node node;
  float x, y, fall, sway, turn;
} flake;

static flake flakes[FLAKES];
static dl_node moon;
static dl_size stage;
static float seconds;

/* From 0 up to 1. */
static float chance(void) {
  static uint32_t seed = 2463534242u;
  seed ^= seed << 13;
  seed ^= seed >> 17;
  seed ^= seed << 5;
  return (float)(seed >> 8) / 16777216.0f;
}

/* A wave of -1 to 1 that comes round each time `turn` is one more: a sine, near enough. */
static float wave(float turn) {
  float part = turn - __builtin_floorf(turn) - 0.5f;
  return 16.0f * part * (__builtin_fabsf(part) - 0.5f);
}

static dl_node shape_in(dl_node group) {
  dl_node shape = dl_node_new(DL_SHAPE);
  dl_node_add(group, shape);
  return shape;
}

DL_INIT void init(float width, float height) {
  stage = (dl_size){width, height};
  dl_node root = dl_root();

  const float whole[] = {0.0f, 1.0f};
  const dl_rgba night[] = {0x0B1030FF, 0x3A4A80FF};
  dl_gradient dusk = dl_gradient_linear(0, 0, 0, height);
  dl_gradient_set_stops(dusk, whole, COUNT(whole), night, COUNT(night));
  dl_node sky = shape_in(root);
  dl_shape_rect(sky, 0, 0, width, height, 0);
  dl_shape_fill_gradient(sky, dusk);
  dl_gradient_drop(dusk);

  /* The moon glows: the same disc, with its shadow all round it. */
  moon = dl_node_new(DL_GROUP);
  dl_node disc = shape_in(moon);
  dl_shape_ellipse(disc, 0, 0, height * 0.09f, height * 0.09f);
  dl_shape_fill(disc, 0xFFF6DCFF);
  dl_effects_drop_shadow(moon, 0xFFE9B0C0, 0, 0, height * 0.04f);
  dl_node_set_position(moon, width * 0.76f, height * 0.22f);
  dl_node_add(root, moon);

  static const char words[] = "Snow, in C";
  dl_node text = dl_node_new(DL_TEXT);
  dl_text_set_text(text, words, sizeof words - 1);
  dl_text_set_font(text, "", 0, height * 0.11f);
  dl_text_fill(text, 0xFFFFFFE6);
  dl_size size;
  dl_text_measure(text, &size);
  dl_node_set_position(text, (width - size.width) / 2, height * 0.36f);
  dl_node_add(root, text);

  /* The nearer a hill is, the lighter, and flakes fall between them. */
  uint32_t made = 0;
  for (uint32_t hill = 0; hill < HILLS; hill++) {
    float near = (float)(hill + 1) / HILLS;
    dl_node ground = shape_in(root);
    float top = height * (0.62f + 0.12f * (float)hill);
    float lean = height * (hill % 2 ? -0.10f : 0.10f);
    dl_shape_move_to(ground, 0, top + lean);
    dl_shape_cubic_to(ground, width * 0.3f, top - lean * 1.6f, width * 0.6f, top + lean * 1.6f,
                      width, top - lean);
    dl_shape_line_to(ground, width, height);
    dl_shape_line_to(ground, 0, height);
    dl_shape_close(ground);
    const dl_rgba snow[HILLS] = {0x7384B4FF, 0xA9B8DDFF, 0xEDF2FFFF};
    dl_shape_fill(ground, snow[hill]);

    for (; made < FLAKES * (hill + 1) / HILLS; made++) {
      flake *it = &flakes[made];
      float radius = height * (0.002f + 0.006f * near * (0.6f + 0.4f * chance()));
      it->node = shape_in(root);
      dl_shape_ellipse(it->node, 0, 0, radius, radius);
      dl_shape_fill(it->node, 0xFFFFFFFF);
      dl_node_set_opacity(it->node, 0.45f + 0.5f * near);
      it->x = width * chance();
      it->y = height * chance();
      it->fall = height * (0.06f + 0.16f * near * (0.7f + 0.3f * chance()));
      it->sway = height * 0.02f * (0.4f + chance());
      it->turn = chance();
    }
  }
}

DL_UPDATE void update(float delta) {
  seconds += delta;
  float wind = stage.width * (0.02f + 0.03f * wave(seconds * 0.07f));
  for (uint32_t nth = 0; nth < FLAKES; nth++) {
    flake *it = &flakes[nth];
    it->y += it->fall * delta;
    it->x += wind * delta;
    if (it->y > stage.height + 8) {
      it->y = -8;
      it->x = stage.width * chance();
    }
    if (it->x > stage.width + 8) it->x -= stage.width + 16;
    float sway = it->sway * wave(seconds * 0.3f + it->turn);
    dl_node_set_position(it->node, it->x + sway, it->y);
  }
  float glow = 1.0f + 0.02f * wave(seconds * 0.4f);
  dl_node_set_scale(moon, glow, glow);
}
