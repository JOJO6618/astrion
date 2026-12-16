// A single listener belongs to Electron's main process. Never expose AV buffers to JS.
#include <node_api.h>
#include <stdlib.h>
#include <string.h>

extern char *astrion_speech_request(const char *json);
extern void astrion_speech_close(void);
static napi_threadsafe_function events;

void astrion_speech_emit(const char *json) {
    if (!events) return;
    char *copy = strdup(json);
    if (copy && napi_call_threadsafe_function(events, copy, napi_tsfn_nonblocking) != napi_ok) free(copy);
}
static void deliver(napi_env env, napi_value callback, void *context, void *payload) {
    if (env && callback) {
        napi_value text, receiver;
        napi_get_undefined(env, &receiver);
        if (napi_create_string_utf8(env, payload, NAPI_AUTO_LENGTH, &text) == napi_ok)
            napi_call_function(env, receiver, callback, 1, &text, NULL);
    }
    free(payload);
}
static void cleanup(void *unused) {
    astrion_speech_close();
    if (events) napi_release_threadsafe_function(events, napi_tsfn_abort);
    events = NULL;
}
static napi_value command(napi_env env, napi_callback_info args) {
    napi_value argv[2], name, result;
    size_t count = 2, length = 0;
    char input[4096];
    if (napi_get_cb_info(env, args, &count, argv, NULL, NULL) != napi_ok || count != 2 ||
        napi_get_value_string_utf8(env, argv[0], input, sizeof(input), &length) != napi_ok || length >= sizeof(input) - 1) {
        napi_throw_type_error(env, NULL, "Invalid speech command");
        return NULL;
    }
    if (!events) {
        napi_create_string_utf8(env, "AstrionSpeech", NAPI_AUTO_LENGTH, &name);
        if (napi_create_threadsafe_function(env, argv[1], NULL, name, 0, 1, NULL, NULL, NULL, deliver, &events) != napi_ok) {
            napi_throw_error(env, NULL, "Speech callback unavailable");
            return NULL;
        }
        napi_unref_threadsafe_function(env, events);
        napi_add_env_cleanup_hook(env, cleanup, NULL);
    }
    char *response = astrion_speech_request(input);
    napi_create_string_utf8(env, response ? response : "{}", NAPI_AUTO_LENGTH, &result);
    free(response);
    return result;
}
NAPI_MODULE_INIT() {
    napi_value method;
    napi_create_function(env, "command", NAPI_AUTO_LENGTH, command, NULL, &method);
    napi_set_named_property(env, exports, "command", method);
    return exports;
}
