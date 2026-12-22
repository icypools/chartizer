/* C ABI of the Chartizer Rust core (core/chartizer-ffi/src). Hand-written, kept in sync with every
 * `pub extern "C" fn` there: scripts/build-rust-core.sh refuses to build when a function is missing from this file
 * (cbindgen isn't required). Strings are UTF-8; every returned string is released with cz_free. Flags are int32
 * (0 / 1). Data calls block: call them off the UI thread. A chart handle is not thread-safe. */
#ifndef CHARTIZER_FFI_H
#define CHARTIZER_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CzChart CzChart; /* opaque: chartizer_core::session::Session */

void cz_free(char *p);
char *cz_version(void);

/* A chart: load, view, studies, draw list. */
CzChart *cz_chart_new(int32_t dark);
void cz_chart_free(CzChart *h);
/* A window's edit or read on its charts (window.rs): room for 32 handles, both come back changed; the core makes and
   frees the charts that come and go. */
char *cz_window(CzChart **charts, int32_t *n, const char *request);
void cz_chart_set_dark(CzChart *h, int32_t dark);
char *cz_chart_symbol(CzChart *h);
char *cz_chart_interval(CzChart *h);
void cz_chart_set_type(CzChart *h, uint32_t index);
void cz_chart_set_studies(CzChart *h, const char *shorts);
void cz_chart_toggle_study(CzChart *h, const char *short_name, int32_t on);
void cz_chart_hover(CzChart *h, double x, double y);
char *cz_chart_command(CzChart *h, const char *json);
double cz_grid_sync(CzChart *const *charts, size_t n, size_t active, int crosshair, int time);
char *cz_chart_render(CzChart *h, double width, double height);

/* AI control commands on a chart (h may be NULL for data commands). */
char *cz_control(CzChart *h, const char *json);

/* Stateless helpers, JSON in and out: {"fn": …}. The Swift apps' bridge uses the "swift.*" functions
 * (core/chartizer-ffi/src/swift_call.rs). */
char *cz_call(const char *json);

/* Direct calls for the Swift apps' hot paths (swift_fast.rs): no JSON on the way. Bars are 6 doubles each (time, open,
 * high, low, close, volume: Swift's Bar as it lies in memory); `off` is added to each time (978307200 for Swift Date's
 * seconds since 2001, 0 for seconds since 1970). Returns 1 an answer, 0 none, -1 failed. */
/* SymbolMap: op 0 yahoo, 1 display, 2 fred, 3 cnbc, 4 dvol, 6 isPerp, 7 unsupported, 8 hasFinancials, 9 hasExtended,
 * 10 multiplier, 11 cap, 12 yahooContract, 13 cryptoParts (exchange, base, quote joined by U+001F). Returns 0 none, 1 a
 * string in *str (cz_free), 2 a flag in *num, 3 a number in *num, -1 failed. */
int32_t cz_symbol(int32_t op, const char *raw, double now, const char *tz, char **str, double *num);
int32_t cz_us_session(double t); /* 0 regular, 1 pre, 2 post, 3 overnight */
int32_t cz_source_values(const char *source, const double *bars, size_t n, double off, double *out);
int32_t cz_ma_values(const char *kind, const char *source, int64_t len, int64_t offset, const double *bars, size_t n, double off, double *out);

/* The Swift apps' chart (swift_chart.rs): the bars, the settings (JSON) and the view (width, height, pointer x and y,
 * another chart's crosshair time, NaN for none, then x, y, w, h of each box labels keep clear of) go to the session,
 * its draw list comes back. */
typedef struct CzDrawList CzDrawList; /* opaque: swift_chart.rs DrawList */
int32_t cz_mirror_bars(CzChart *h, const double *bars, size_t n, const char *compare);
int32_t cz_mirror_state(CzChart *h, const char *json);
int32_t cz_mirror_view(CzChart *h, const double *v, size_t n);
CzDrawList *cz_mirror_render(CzChart *h);
const double *cz_drawlist_nums(const CzDrawList *d, size_t *n);
const uint8_t *cz_drawlist_text(const CzDrawList *d, size_t *n);
/* A window's chart from the "ops" text its core call answered, as a draw list. */
CzDrawList *cz_drawlist_from_ops(const char *ops);
void cz_drawlist_free(CzDrawList *d);
/* How labels are measured (width, height); NULL: the core's estimate. */
typedef void (*CzMeasure)(const uint8_t *text, size_t len, double size, int32_t weight, int32_t face, double *out);
void cz_set_text_measure(CzMeasure cb);
/* The payoff chart, per frame: its P&L range (has_view: pnl_lo / pnl_hi as they are) into out[2]; its round ticks,
 * one per line ("<value bits in hex>\t<label>", P&L ticks, a line "|", price ticks); the hover readout at a fraction
 * of the width (prices, at_expiry, at_date: n points each). Strings freed with cz_free. */
void cz_payoff_range(const double *at_expiry, size_t n_exp, const double *at_date, size_t n_date, int32_t has_view, double pnl_lo, double pnl_hi, double *out);
char *cz_payoff_ticks(double lo, double hi, double x0, double x1);
char *cz_payoff_readout(const double *prices, const double *at_expiry, const double *at_date, size_t n, double fraction);
/* cz_call's "swift.*" functions alone (the apps link only these, not the rest of cz_call). */
char *cz_swift_call(const char *json);
/* The shell's HTTP sender for the brokers' requests (swift_broker.rs): takes a request as JSON, answers
   {"status","body"} or {"error"} in a string from malloc (the core frees it). NULL forgets it. */
typedef char *(*CzHttpCallback)(const char *request);
void cz_broker_set_http(CzHttpCallback cb);
/* chartizer-data's HTTP through the app: the handler performs the request (JSON: method, url, headers, body (base64),
   timeout) and calls cz_http_reply with the slot before it returns; status < 0 for an error (its text in error). */
typedef void (*CzHttp)(void *slot, const char *request);
void cz_set_http(CzHttp handler);
/* The live trades' websockets, carried by the app: op 0 open text (a URL) as socket id, 1 send text, 2 ping, 3 close.
   It answers with cz_socket_event: kind 0 a message, 1 a pong, 2 the socket failed. */
typedef void (*CzSocket)(const char *venue, int32_t op, uint64_t id, const char *text);
void cz_set_sockets(CzSocket handler);
void cz_socket_event(const char *venue, uint64_t id, int32_t kind, const char *text);
void cz_http_reply(void *slot, int32_t status, const uint8_t *body, size_t len, const char *error);

char *cz_search(const char *query, const char *watchlist, int32_t online);
char *cz_catalog(void);
char *cz_quotes(const char *symbols);
char *cz_display(const char *symbol);
char *cz_watchlists(const char *json, const char *seed);
char *cz_watchlist_apply(const char *json, const char *op);
char *cz_uuid(const char *seed);

#ifdef __cplusplus
}
#endif

#endif /* CHARTIZER_FFI_H */
