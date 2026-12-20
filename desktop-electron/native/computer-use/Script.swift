import Foundation
import JavaScriptCore

// A fresh process and JS global for every script. No JSExport objects, Node,
// filesystem, network, process or native Cocoa bindings enter this context.
func runScript() throws {
    guard let line = readLine(), let source = try decode(line)["script"] as? String, source.utf8.count <= 65536,
          let js = JSContext() else { throw Stop("invalid_script") }
    let watchdog = DispatchSource.makeTimerSource(queue:DispatchQueue.global())
    watchdog.schedule(deadline:.now(),repeating:.milliseconds(40))
    watchdog.setEventHandler {
        var usage = rusage()
        if getrusage(RUSAGE_SELF,&usage) == 0 && usage.ru_maxrss > 128 * 1024 * 1024 { exit(71) }
    }
    watchdog.resume()
    defer { watchdog.cancel() }
    let request: @convention(block) (String) -> String = { json in
        guard json.utf8.count <= 512*1024, let row = try? decode(json) else { return "{\"success\":false}" }
        send(["step":row]); guard let reply = readLine() else { exit(0) }; return reply
    }
    var complete = false
    let finish: @convention(block) (String) -> Void = { json in
        guard !complete, json.utf8.count <= 512*1024, let row = try? decode(json) else { return }
        complete = true; send(["done":row])
    }
    js.setObject(request, forKeyedSubscript:"desktopRequest" as NSString)
    js.setObject(finish, forKeyedSubscript:"desktopFinish" as NSString)
    js.exceptionHandler = { _, _ in send(["error":"script_syntax"]); exit(1) }
    js.evaluateScript("""
    ((call, finish) => {
      'use strict';
      const desktop = (action, args = {}) => {
        const result = JSON.parse(call(JSON.stringify({action, arguments:args})));
        if (!result.success) throw new Error(result.code || 'step_failed');
        return result;
      };
      const run = async () => {
        \(source)
      };
      run().then(value => finish(JSON.stringify({value:value ?? null})))
           .catch(e => finish(JSON.stringify({error:String(e).slice(0,500)})));
    })(desktopRequest, desktopFinish)
    """)
    if !complete { throw Stop("script_no_result") }
}
