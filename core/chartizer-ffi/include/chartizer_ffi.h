/* C ABI of the Chartizer Rust core (core/chartizer-ffi/src), as the Mac and iPhone link it (Windows and Android name
 * the same functions in Native.cs and Native.kt). Hand-written, kept in step with every `pub extern "C" fn` there:
 * scripts/build-rust-core.sh refuses to build when one is missing here. Strings are UTF-8; every returned string is
 * released with cz_free. Flags are int32 (0 / 1). A chart is known by the id the core's window calls give; any thread
 * may use it. */
#ifndef CHARTIZER_FFI_H
#define CHARTIZER_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Everything but a chart's own drawing: {"fn": …} in, JSON out. */
char *cz_call(const char *json);
void cz_free(char *p);
/* A symbol's short name. */
char *cz_symbol_name(const char *raw);

/* A chart: a command (JSON), the pointer, light or dark, its draw list as JSON. */
char *cz_chart_command(size_t h, const char *json);
void cz_chart_hover(size_t h, double x, double y);
void cz_chart_set_dark(size_t h, int32_t dark);
char *cz_chart_render(size_t h, double width, double height);

/* A draw list as numbers and text in memory (draw_list.rs has the layout): a chart's (NULL: it is gone), or a window's
 * from the "ops" text its call answered. */
typedef struct CzDrawList CzDrawList;
CzDrawList *cz_chart_draw(size_t h, double width, double height);
CzDrawList *cz_drawlist_from_ops(const char *ops);
const double *cz_drawlist_nums(const CzDrawList *d, size_t *n);
const uint8_t *cz_drawlist_text(const CzDrawList *d, size_t *n);
void cz_drawlist_free(CzDrawList *d);

/* How labels are measured (width, height); NULL: the core's estimate. */
typedef void (*CzMeasure)(const uint8_t *text, size_t len, double size, int32_t weight, int32_t face, double *out);
void cz_set_text_measure(CzMeasure cb);

/* The core's requests through the app: the handler performs one (JSON: method, url, headers, body (base64), timeout) and
 * calls cz_http_reply with the slot before it returns; status < 0 for an error (its text in error). */
typedef void (*CzHttp)(void *slot, const char *request);
void cz_set_http(CzHttp handler);
void cz_http_reply(void *slot, int32_t status, const uint8_t *body, size_t len, const char *error);

/* The core's websockets through the app: op 0 open text (a URL) as socket id, 1 send text, 2 ping, 3 close. It answers
 * with cz_socket_event: kind 0 a message, 1 a pong, 2 the socket failed. */
typedef void (*CzSocket)(int32_t op, uint64_t id, const char *text);
void cz_set_sockets(CzSocket handler);
void cz_socket_event(uint64_t id, int32_t kind, const char *text);

#ifdef __cplusplus
}
#endif

#endif /* CHARTIZER_FFI_H */
