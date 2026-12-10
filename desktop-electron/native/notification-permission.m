#import <Foundation/Foundation.h>
#import <UserNotifications/UserNotifications.h>
#include <node_api.h>
#include <stdlib.h>

typedef struct {
    napi_async_work work;
    napi_deferred promise;
    const char *status;
} PermissionQuery;

static const char *permissionStatus(UNAuthorizationStatus status) {
    switch (status) {
        case UNAuthorizationStatusAuthorized:
        case UNAuthorizationStatusProvisional:
            return "authorized";
        case UNAuthorizationStatusDenied:
            return "denied";
        case UNAuthorizationStatusNotDetermined:
            return "notDetermined";
        default:
            return "unknown";
    }
}

static void querySettings(napi_env env, void *data) {
    PermissionQuery *query = data;
    @autoreleasepool {
        @try {
            // Query inside the main Electron process so macOS uses its application bundle.
            dispatch_semaphore_t done = dispatch_semaphore_create(0);
            __block UNAuthorizationStatus status;
            [[UNUserNotificationCenter currentNotificationCenter]
                getNotificationSettingsWithCompletionHandler:^(UNNotificationSettings *settings) {
                    status = settings.authorizationStatus;
                    dispatch_semaphore_signal(done);
                }];
            if (dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC)) == 0) {
                query->status = permissionStatus(status);
            }
        } @catch (NSException *exception) {
            // Development executables may lack an application bundle identity.
            query->status = "unknown";
        }
    }
}

static void completeQuery(napi_env env, napi_status status, void *data) {
    PermissionQuery *query = data;
    napi_value result;
    napi_create_string_utf8(env, status == napi_ok ? query->status : "unknown", NAPI_AUTO_LENGTH, &result);
    napi_resolve_deferred(env, query->promise, result);
    napi_delete_async_work(env, query->work);
    free(query);
}

static napi_value getPermission(napi_env env, napi_callback_info info) {
    PermissionQuery *query = calloc(1, sizeof(*query));
    if (!query) {
        napi_throw_error(env, NULL, "Unable to allocate notification permission query");
        return NULL;
    }
    query->status = "unknown";
    napi_value promise;
    napi_value label;
    if (napi_create_promise(env, &query->promise, &promise) == napi_ok &&
        napi_create_string_utf8(env, "Notification permission", NAPI_AUTO_LENGTH, &label) == napi_ok &&
        napi_create_async_work(env, NULL, label, querySettings, completeQuery, query, &query->work) == napi_ok &&
        napi_queue_async_work(env, query->work) == napi_ok) {
        return promise;
    }
    if (query->work) napi_delete_async_work(env, query->work);
    free(query);
    napi_throw_error(env, NULL, "Unable to start notification permission query");
    return NULL;
}

NAPI_MODULE_INIT() {
    napi_value getter;
    napi_create_function(env, "getPermission", NAPI_AUTO_LENGTH, getPermission, NULL, &getter);
    napi_set_named_property(env, exports, "getPermission", getter);
    return exports;
}
