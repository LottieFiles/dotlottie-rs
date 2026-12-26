/* Write a dotLottie script in C or C++. What each function does is in `script.wit`, which
 * this has the names and the order of. See ../README.md for how to compile one.
 *
 * A test holds this file to `script.wit`: a function added there is to be added here. */
#ifndef DOTLOTTIE_SCRIPT_H
#define DOTLOTTIE_SCRIPT_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* What the player calls: `DL_INIT void init(float width, float height)` once, and then
 * `DL_UPDATE void update(float delta)` each frame. */
#define DL_INIT __attribute__((export_name("dotlottie:script/lifecycle@0.1.0#init")))
#define DL_UPDATE __attribute__((export_name("dotlottie:script/lifecycle@0.1.0#update")))
/* And what `dl_jobs_run` has called: `DL_JOB void job(uint32_t index)`. */
#define DL_JOB __attribute__((export_name("dotlottie:script/work@0.1.0#job")))

/* What a worker does with a message: `DL_MESSAGE void message(const uint8_t *at, uint32_t len)`.
 * It needs `DL_ROOM` too. */
#define DL_MESSAGE __attribute__((export_name("dotlottie:script/inbox@0.1.0#message")))

/* Room for what `dl_inputs_text`, `dl_inputs_numbers` and `dl_worker_poll` give, and for the
 * messages of a worker, which need it: once, outside of all functions, `DL_ROOM(4096)`. Each
 * writes over what the last gave. The script is stopped if one is longer than that. */
#define DL_ROOM(bytes)                                                           \
  __attribute__((export_name("cabi_realloc"))) void *dl_room(                    \
      void *old, uint32_t old_len, uint32_t align, uint32_t len) {               \
    static uint8_t room[bytes] __attribute__((aligned(8)));                      \
    (void)old, (void)old_len, (void)align;                                       \
    if (len > sizeof room) __builtin_trap();                                     \
    return room;                                                                 \
  }

#define DL_IMPORT(interface, name)                                              \
  __attribute__((import_module("dotlottie:script/" interface "@0.1.0"),         \
                 import_name(name))) extern

/* 0xRRGGBBAA */
typedef uint32_t dl_rgba;
/* Each is to be dropped once it is not used here any more. A node that was added stays. */
typedef uint32_t dl_node;
typedef uint32_t dl_gradient;
/* What plays goes on without either. */
typedef uint32_t dl_sound;
typedef uint32_t dl_playback;

typedef struct { float width, height; } dl_size;
typedef struct { bool is_some; float x, y, width, height; } dl_maybe_rect;
typedef struct { bool is_some; float width, height; } dl_maybe_size;
typedef struct { bool is_some; float frames, seconds, width, height; } dl_maybe_info;
typedef struct { bool is_some; float begin, end; } dl_maybe_frames;
/* Which slot of an animation it is, the same for each node that shows that. */
typedef uint32_t dl_slot;
typedef struct { bool is_some; dl_slot slot; } dl_maybe_slot;
typedef enum {
  DL_SLOT_COLOR, DL_SLOT_TEXT, DL_SLOT_IMAGE, DL_SLOT_NUMBER, DL_SLOT_POINT
} dl_slot_kind;

typedef struct { bool is_some; dl_sound sound; } dl_maybe_sound;
typedef struct { bool is_some; float seconds; } dl_maybe_seconds;

typedef enum { DL_GROUP, DL_SHAPE, DL_TEXT, DL_PICTURE, DL_ANIMATION } dl_kind;
typedef enum {
  DL_BLEND_NORMAL, DL_BLEND_MULTIPLY, DL_BLEND_SCREEN, DL_BLEND_OVERLAY, DL_BLEND_DARKEN,
  DL_BLEND_LIGHTEN, DL_BLEND_COLOR_DODGE, DL_BLEND_COLOR_BURN, DL_BLEND_HARD_LIGHT,
  DL_BLEND_SOFT_LIGHT, DL_BLEND_DIFFERENCE, DL_BLEND_EXCLUSION, DL_BLEND_HUE,
  DL_BLEND_SATURATION, DL_BLEND_COLOR, DL_BLEND_LUMINOSITY, DL_BLEND_ADD
} dl_blend;
typedef enum {
  DL_MASK_ALPHA, DL_MASK_INVERSE_ALPHA, DL_MASK_LUMA, DL_MASK_INVERSE_LUMA, DL_MASK_ADD,
  DL_MASK_SUBTRACT, DL_MASK_INTERSECT, DL_MASK_DIFFERENCE, DL_MASK_LIGHTEN, DL_MASK_DARKEN
} dl_mask;
typedef enum { DL_SPREAD_PAD, DL_SPREAD_REFLECT, DL_SPREAD_REPEAT } dl_spread;
typedef struct { float offset; dl_rgba color; } dl_gradient_stop;
/* A node, by what `dl_node_id` answers for it. */
typedef struct { bool is_some; uint32_t id; } dl_maybe_id;
typedef enum { DL_CAP_BUTT, DL_CAP_ROUND, DL_CAP_SQUARE } dl_cap;
typedef enum { DL_JOIN_MITER, DL_JOIN_ROUND, DL_JOIN_BEVEL } dl_join;
typedef enum { DL_FILL_NON_ZERO, DL_FILL_EVEN_ODD } dl_fill_rule;
typedef enum {
  DL_WRAP_NONE, DL_WRAP_CHARACTER, DL_WRAP_WORD, DL_WRAP_SMART, DL_WRAP_ELLIPSIS
} dl_wrap;
typedef enum { DL_FILTER_SMOOTH, DL_FILTER_NEAREST } dl_filter;
/* What a `dl_event` is of, and the bits of its modifiers. */
enum {
  DL_POINTER_MOVE = 1, DL_POINTER_DOWN, DL_POINTER_UP, DL_POINTER_LEAVE, DL_POINTER_CANCEL,
  DL_WHEEL, DL_KEY_DOWN, DL_KEY_UP, DL_CHARACTER, DL_BLUR
};
enum { DL_SHIFT = 1, DL_CONTROL = 2, DL_ALT = 4, DL_META = 8, DL_REPEAT = 16 };
/* One thing that happened: see `device` in `script.wit`. */
typedef struct {
  uint8_t kind, modifiers;
  uint16_t pointer;
  uint32_t code;
  float x, y, dx, dy, pressure, age;
} dl_event;
typedef struct { bool is_some; dl_event event; } dl_maybe_event;
typedef struct { float x, y, width, height; } dl_rect;
/* How far a font reaches above and below the baseline, and from one line to the next. */
typedef struct { float ascent, descent, line_height; } dl_line_metrics;
/* The time of day: seconds since 1970 began in UTC, and how many more the user's clock has. */
typedef struct { uint32_t seconds; float fraction; int32_t utc_offset; } dl_time;
/* Which input it is. It is the same for as long as the script runs. */
typedef uint32_t dl_input;
typedef struct { bool is_some; dl_input input; } dl_maybe_input;
typedef enum {
  DL_INPUT_NUMBER, DL_INPUT_BOOLEAN, DL_INPUT_COLOR, DL_INPUT_CHOICE, DL_INPUT_TEXT,
  DL_INPUT_TRIGGER, DL_INPUT_NUMBERS
} dl_input_kind;
/* Without a null at its end. */
typedef struct { const char *data; uint32_t len; } dl_string;
typedef struct { const float *data; uint32_t count; } dl_floats;
/* What `dl_shape_set_path` takes. */
enum { DL_CLOSE, DL_MOVE, DL_LINE, DL_CUBIC };

/* device. All that happened since the last `update`:
 *
 *   dl_maybe_event it;
 *   for (uint32_t nth = 0; dl_device_event_at(nth, &it), it.is_some; nth++) ... */
DL_IMPORT("device", "event-at") void dl_device_event_at(uint32_t index, dl_maybe_event *to);
DL_IMPORT("device", "viewport") void dl_device_viewport(dl_rect *to);
DL_IMPORT("device", "canvas-size") void dl_device_canvas_size(dl_size *to);

/* inputs. What the app and the script share, as the manifest lists it: both read it and
 * both set it. Look them up in `init`. */
DL_IMPORT("inputs", "find")
void dl_inputs_find(const char *id, uint32_t len, dl_input_kind kind, dl_maybe_input *to);
DL_IMPORT("inputs", "changed") bool dl_inputs_changed(dl_input i);
DL_IMPORT("inputs", "number") float dl_inputs_number(dl_input i);
DL_IMPORT("inputs", "boolean") bool dl_inputs_boolean(dl_input i);
DL_IMPORT("inputs", "color") dl_rgba dl_inputs_color(dl_input i);
DL_IMPORT("inputs", "choice") uint32_t dl_inputs_choice(dl_input i);
/* These two need a `DL_ROOM`. */
DL_IMPORT("inputs", "text") void dl_inputs_text(dl_input i, dl_string *to);
DL_IMPORT("inputs", "numbers") void dl_inputs_numbers(dl_input i, dl_floats *to);
DL_IMPORT("inputs", "set-number") void dl_inputs_set_number(dl_input i, float value);
DL_IMPORT("inputs", "set-boolean") void dl_inputs_set_boolean(dl_input i, bool value);
DL_IMPORT("inputs", "set-color") void dl_inputs_set_color(dl_input i, dl_rgba value);
DL_IMPORT("inputs", "set-choice") void dl_inputs_set_choice(dl_input i, uint32_t value);
DL_IMPORT("inputs", "set-text")
void dl_inputs_set_text(dl_input i, const char *text, uint32_t len);
DL_IMPORT("inputs", "set-numbers")
void dl_inputs_set_numbers(dl_input i, const float *numbers, uint32_t count);
DL_IMPORT("inputs", "fired") uint32_t dl_inputs_fired(dl_input i);
DL_IMPORT("inputs", "fire") void dl_inputs_fire(dl_input i);

/* scene */
DL_IMPORT("scene", "[constructor]node") dl_node dl_node_new(dl_kind kind);
DL_IMPORT("scene", "[resource-drop]node") void dl_node_drop(dl_node n);
DL_IMPORT("scene", "[method]node.duplicate") dl_node dl_node_duplicate(dl_node n);
DL_IMPORT("scene", "[method]node.id") uint32_t dl_node_id(dl_node n);
DL_IMPORT("scene", "[method]node.add") void dl_node_add(dl_node n, dl_node child);
DL_IMPORT("scene", "[method]node.insert-before")
void dl_node_insert_before(dl_node n, dl_node child, dl_node sibling);
DL_IMPORT("scene", "[method]node.detach") void dl_node_detach(dl_node n);
DL_IMPORT("scene", "[method]node.set-position") void dl_node_set_position(dl_node n, float x, float y);
DL_IMPORT("scene", "[method]node.set-rotation") void dl_node_set_rotation(dl_node n, float radians);
DL_IMPORT("scene", "[method]node.set-scale") void dl_node_set_scale(dl_node n, float x, float y);
DL_IMPORT("scene", "[method]node.set-pivot") void dl_node_set_pivot(dl_node n, float x, float y);
DL_IMPORT("scene", "[method]node.set-transform")
void dl_node_set_transform(dl_node n, float a, float b, float c, float d, float tx, float ty);
DL_IMPORT("scene", "[method]node.set-opacity") void dl_node_set_opacity(dl_node n, float opacity);
DL_IMPORT("scene", "[method]node.set-visible") void dl_node_set_visible(dl_node n, bool visible);
DL_IMPORT("scene", "[method]node.set-blend") void dl_node_set_blend(dl_node n, dl_blend blend);
/* `has_shape` and `has_source` are whether there is one, or else it is taken away. */
DL_IMPORT("scene", "[method]node.set-clip")
void dl_node_set_clip(dl_node n, bool has_shape, dl_node shape);
DL_IMPORT("scene", "[method]node.set-mask")
void dl_node_set_mask(dl_node n, bool has_source, dl_node source, dl_mask mask);
DL_IMPORT("scene", "[method]node.bounds") void dl_node_bounds(dl_node n, dl_maybe_rect *to);
DL_IMPORT("scene", "[method]node.contains") bool dl_node_contains(dl_node n, float x, float y);
DL_IMPORT("scene", "root") dl_node dl_root(void);
DL_IMPORT("scene", "pick") void dl_pick(float x, float y, dl_maybe_id *to);

/* paint */
DL_IMPORT("paint", "[static]gradient.linear")
dl_gradient dl_gradient_linear(float x1, float y1, float x2, float y2);
DL_IMPORT("paint", "[static]gradient.radial")
dl_gradient dl_gradient_radial(float cx, float cy, float r, float fx, float fy, float fr);
DL_IMPORT("paint", "[static]gradient.conic")
dl_gradient dl_gradient_conic(float cx, float cy, float radians);
DL_IMPORT("paint", "[resource-drop]gradient") void dl_gradient_drop(dl_gradient g);
DL_IMPORT("paint", "[method]gradient.set-stops")
void dl_gradient_set_stops(dl_gradient g, const dl_gradient_stop *stops, uint32_t count);
DL_IMPORT("paint", "[method]gradient.set-spread")
void dl_gradient_set_spread(dl_gradient g, dl_spread spread);
DL_IMPORT("paint", "[method]gradient.set-transform")
void dl_gradient_set_transform(dl_gradient g, float a, float b, float c, float d, float tx, float ty);

/* shape */
DL_IMPORT("shape", "clear") void dl_shape_clear(dl_node n);
DL_IMPORT("shape", "move-to") void dl_shape_move_to(dl_node n, float x, float y);
DL_IMPORT("shape", "line-to") void dl_shape_line_to(dl_node n, float x, float y);
DL_IMPORT("shape", "cubic-to")
void dl_shape_cubic_to(dl_node n, float x1, float y1, float x2, float y2, float x, float y);
DL_IMPORT("shape", "close") void dl_shape_close(dl_node n);
DL_IMPORT("shape", "rect")
void dl_shape_rect(dl_node n, float x, float y, float width, float height, float radius);
DL_IMPORT("shape", "ellipse") void dl_shape_ellipse(dl_node n, float cx, float cy, float rx, float ry);
DL_IMPORT("shape", "set-path")
void dl_shape_set_path(dl_node n, const uint8_t *verbs, uint32_t verb_count,
                       const float *points, uint32_t number_count);
DL_IMPORT("shape", "fill") void dl_shape_fill(dl_node n, dl_rgba color);
DL_IMPORT("shape", "fill-gradient") void dl_shape_fill_gradient(dl_node n, dl_gradient gradient);
DL_IMPORT("shape", "set-fill-rule") void dl_shape_set_fill_rule(dl_node n, dl_fill_rule rule);
DL_IMPORT("shape", "stroke") void dl_shape_stroke(dl_node n, float width, dl_rgba color);
DL_IMPORT("shape", "stroke-gradient")
void dl_shape_stroke_gradient(dl_node n, float width, dl_gradient gradient);
DL_IMPORT("shape", "set-stroke-style")
void dl_shape_set_stroke_style(dl_node n, dl_cap cap, dl_join join, float miter_limit);
DL_IMPORT("shape", "set-stroke-first") void dl_shape_set_stroke_first(dl_node n, bool first);
DL_IMPORT("shape", "set-dash")
void dl_shape_set_dash(dl_node n, const float *pattern, uint32_t count, float offset);
DL_IMPORT("shape", "set-trim")
void dl_shape_set_trim(dl_node n, float begin, float end, bool together);

/* text */
DL_IMPORT("text", "set-text") void dl_text_set_text(dl_node n, const char *text, uint32_t len);
DL_IMPORT("text", "set-font")
void dl_text_set_font(dl_node n, const char *name, uint32_t len, float size);
DL_IMPORT("text", "fill") void dl_text_fill(dl_node n, dl_rgba color);
DL_IMPORT("text", "fill-gradient") void dl_text_fill_gradient(dl_node n, dl_gradient gradient);
DL_IMPORT("text", "set-outline") void dl_text_set_outline(dl_node n, float width, dl_rgba color);
DL_IMPORT("text", "set-italic") void dl_text_set_italic(dl_node n, float shear);
DL_IMPORT("text", "set-spacing") void dl_text_set_spacing(dl_node n, float letter, float line);
DL_IMPORT("text", "set-align") void dl_text_set_align(dl_node n, float x, float y);
DL_IMPORT("text", "set-box") void dl_text_set_box(dl_node n, float width, float height, dl_wrap wrap);
DL_IMPORT("text", "line-count") uint32_t dl_text_line_count(dl_node n);
DL_IMPORT("text", "measure") void dl_text_measure(dl_node n, dl_size *to);
DL_IMPORT("text", "metrics") void dl_text_metrics(dl_node n, dl_line_metrics *to);

/* picture */
DL_IMPORT("picture", "load") bool dl_picture_load(dl_node n, const char *asset, uint32_t len);
DL_IMPORT("picture", "set-pixels")
void dl_picture_set_pixels(dl_node n, uint32_t width, uint32_t height, const uint8_t *rgba, uint32_t len);
DL_IMPORT("picture", "set-size") void dl_picture_set_size(dl_node n, float width, float height);
DL_IMPORT("picture", "natural-size") void dl_picture_natural_size(dl_node n, dl_maybe_size *to);
DL_IMPORT("picture", "set-filter") void dl_picture_set_filter(dl_node n, dl_filter filter);

/* animation */
DL_IMPORT("animation", "load")
void dl_animation_load(dl_node n, const char *id, uint32_t len, dl_maybe_info *to);
DL_IMPORT("animation", "play") void dl_animation_play(dl_node n);
DL_IMPORT("animation", "pause") void dl_animation_pause(dl_node n);
DL_IMPORT("animation", "frame") float dl_animation_frame(dl_node n);
DL_IMPORT("animation", "set-frame") void dl_animation_set_frame(dl_node n, float frame);
DL_IMPORT("animation", "set-speed") void dl_animation_set_speed(dl_node n, float speed);
DL_IMPORT("animation", "set-looping") void dl_animation_set_looping(dl_node n, bool looping);
DL_IMPORT("animation", "set-segment") void dl_animation_set_segment(dl_node n, float begin, float end);
DL_IMPORT("animation", "is-complete") bool dl_animation_is_complete(dl_node n);
DL_IMPORT("animation", "marker")
void dl_animation_marker(dl_node n, const char *name, uint32_t len, dl_maybe_frames *to);

/* slots, of what an animation node shows */
DL_IMPORT("slots", "find")
void dl_slots_find(dl_node n, const char *id, uint32_t len, dl_slot_kind kind, dl_maybe_slot *to);
DL_IMPORT("slots", "set-color") void dl_slots_set_color(dl_node n, dl_slot slot, dl_rgba value);
DL_IMPORT("slots", "set-text")
void dl_slots_set_text(dl_node n, dl_slot slot, const char *text, uint32_t len);
DL_IMPORT("slots", "set-image")
bool dl_slots_set_image(dl_node n, dl_slot slot, const char *asset, uint32_t len);
DL_IMPORT("slots", "set-number") void dl_slots_set_number(dl_node n, dl_slot slot, float value);
DL_IMPORT("slots", "set-point") void dl_slots_set_point(dl_node n, dl_slot slot, float x, float y);
DL_IMPORT("slots", "reset") void dl_slots_reset(dl_node n, dl_slot slot);

/* effects, of groups */
// Has DL_JOB called with each number below `count`, on any thread, and goes on once all
// are done. A job may write what no other reads or writes, and call none of these, nor a
// malloc that knows nothing of threads. It has 64 KiB of stack: one that needs more stops
// the script.
DL_IMPORT("jobs", "run") void dl_jobs_run(uint32_t count);

/* workers: copies of the script that have memories of their own, for what takes longer than
 * a frame */
typedef uint32_t dl_worker;
typedef struct { bool is_some; const uint8_t *at; uint32_t len; } dl_answer;
// Up to 16. Its variables are there until it is dropped, and are not the script's.
DL_IMPORT("workers", "[constructor]worker") dl_worker dl_worker_new(void);
// Has DL_MESSAGE called there with a copy of it, after those sent before.
DL_IMPORT("workers", "[method]worker.post")
void dl_worker_post(dl_worker w, const void *message, uint32_t len);
// The next of what it answered. That is there from the start of a later frame on.
DL_IMPORT("workers", "[method]worker.poll") void dl_worker_poll(dl_worker w, dl_answer *answer);
DL_IMPORT("workers", "[resource-drop]worker") void dl_worker_drop(dl_worker w);
// Only in a worker, which may call nothing else of these: answers its script, as often as it
// likes.
DL_IMPORT("workers", "answer") void dl_worker_answer(const void *message, uint32_t len);

DL_IMPORT("effects", "clear") void dl_effects_clear(dl_node n);
DL_IMPORT("effects", "blur") void dl_effects_blur(dl_node n, float sigma);
DL_IMPORT("effects", "motion-blur") void dl_effects_motion_blur(dl_node n, float distance, float radians);
DL_IMPORT("effects", "drop-shadow")
void dl_effects_drop_shadow(dl_node n, dl_rgba color, float radians, float distance, float sigma);
DL_IMPORT("effects", "fill") void dl_effects_fill(dl_node n, dl_rgba color);
DL_IMPORT("effects", "tint")
void dl_effects_tint(dl_node n, dl_rgba black, dl_rgba white, float intensity);
DL_IMPORT("effects", "tritone")
void dl_effects_tritone(dl_node n, dl_rgba shadow, dl_rgba midtone, dl_rgba highlight, float blend);

/* system. `dl_system_log("here", 4)` is a line for whoever builds the script. */
DL_IMPORT("system", "log") void dl_system_log(const char *message, uint32_t len);
DL_IMPORT("system", "now") void dl_system_now(dl_time *to);
DL_IMPORT("system", "seed") uint32_t dl_system_seed(void);
/* Whether the player has what a later version of this file added, by its name in `script.wit`,
 * such as "scene.blend.add". */
DL_IMPORT("system", "has") bool dl_system_has(const char *name, uint32_t len);

/* sounds and music */
DL_IMPORT("audio", "[static]sound.load")
void dl_sound_load(const char *asset, uint32_t len, dl_maybe_sound *to);
DL_IMPORT("audio", "[static]sound.from-samples")
dl_sound dl_sound_from_samples(uint32_t rate, bool stereo, const float *samples, uint32_t count);
DL_IMPORT("audio", "[method]sound.seconds") float dl_sound_seconds(dl_sound s);
DL_IMPORT("audio", "[method]sound.play") dl_playback dl_sound_play(dl_sound s, float delay);
DL_IMPORT("audio", "[resource-drop]sound") void dl_sound_drop(dl_sound s);
DL_IMPORT("audio", "[method]playback.set-looping")
void dl_playback_set_looping(dl_playback p, bool looping);
DL_IMPORT("audio", "[method]playback.set-volume")
void dl_playback_set_volume(dl_playback p, float volume, float seconds);
DL_IMPORT("audio", "[method]playback.set-speed")
void dl_playback_set_speed(dl_playback p, float speed, float seconds);
DL_IMPORT("audio", "[method]playback.pause") void dl_playback_pause(dl_playback p);
DL_IMPORT("audio", "[method]playback.resume") void dl_playback_resume(dl_playback p);
DL_IMPORT("audio", "[method]playback.stop") void dl_playback_stop(dl_playback p, float seconds);
DL_IMPORT("audio", "[method]playback.position")
void dl_playback_position(dl_playback p, dl_maybe_seconds *to);
DL_IMPORT("audio", "[resource-drop]playback") void dl_playback_drop(dl_playback p);

#ifdef __cplusplus
}
#endif

#endif
