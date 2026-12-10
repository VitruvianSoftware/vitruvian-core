// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

import Foundation

// The small Python program that runs mlx-audio's speech server for
// Vitruvian Speaker, written into the runtime folder at each start
// (`launcher.py`). It serves mlx-audio 0.6.8's FastAPI `app` (the module
// object `mlx_audio.server.app`, which mlx-audio's own CLI hands to
// uvicorn) on a Unix socket instead of a TCP port, with no CORS layer,
// loads only the pinned model revisions (the three voice models and the
// listen-back check, `AIVoiceListenBack`), and exits as soon as the
// supervisor that started it is gone, so it is never left running.

public enum AIVoiceLauncher {
    public static let script = #"""
    # Vitruvian Speaker's AI voice server. Written by Vitruvian Speaker at
    # each start; edits are overwritten.
    #
    # usage: python -I launcher.py <socket folder> <supervisor pid> <checker repo> <repo>=<revision>...
    import gc
    import os
    import sys
    import threading
    import time


    def watch_parent(parent):
        # The supervisor gone (killed, or exited at its time limit): stop too.
        while True:
            if os.getppid() != parent:
                os._exit(0)
            time.sleep(1)


    def main():
        socket_folder, parent, checker = sys.argv[1], int(sys.argv[2]), sys.argv[3]
        pins = dict(arg.split("=", 1) for arg in sys.argv[4:])
        threading.Thread(target=watch_parent, args=(parent,), daemon=True).start()
        if os.getppid() != parent:
            os._exit(0)

        from fastapi.middleware.cors import CORSMiddleware
        import mlx.core as mx
        from mlx_audio import server
        from mlx_audio.utils import get_model_path

        # Cap MLX's idle Metal buffer cache and drain it after each HTTP request
        # so speech synthesis scratch buffers return to macOS promptly.
        mx.set_cache_limit(256 * 1024 * 1024)

        load_unpinned = server.load_model

        def load_pinned(name):
            revision = pins.get(name)
            if revision is None:
                raise ValueError(f"{name} is not a model Vitruvian Speaker uses")
            path = str(get_model_path(name, revision=revision))
            if name != checker:
                return load_unpinned(path)
            # The listen-back check (Parakeet). mlx-audio tells a model's kind
            # from its name, which a snapshot folder does not carry, so the
            # speech-to-text loader is called with it. Its weights are 32-bit;
            # held in bfloat16 they take half the memory and hear the same.
            from mlx_audio.stt.utils import load_model as load_stt

            model = load_stt(path, model_type="parakeet")
            model.set_dtype(mx.bfloat16)
            mx.eval(model.parameters())
            gc.collect()
            mx.clear_cache()
            return model

        server.load_model = load_pinned
        remove_unwrapped = server.model_provider.remove_model

        async def remove_and_clear(name):
            removed = await remove_unwrapped(name)
            gc.collect()
            mx.clear_cache()
            return removed

        server.model_provider.remove_model = remove_and_clear
        # The socket is the only way in; no browser should be told it may call.
        server.app.user_middleware = [m for m in server.app.user_middleware if m.cls is not CORSMiddleware]

        class ClearCacheMiddleware:
            def __init__(self, app):
                self.app = app

            async def __call__(self, scope, receive, send):
                try:
                    await self.app(scope, receive, send)
                finally:
                    if scope["type"] == "http":
                        mx.clear_cache()

        server.app.add_middleware(ClearCacheMiddleware)

        import uvicorn

        os.chdir(socket_folder)
        try:
            os.unlink("server.sock")
        except FileNotFoundError:
            pass
        uvicorn.run(server.app, uds="server.sock", workers=1, loop="asyncio", log_level="info")


    main()
    """#

    /// The launcher's arguments after the script's path: the socket
    /// folder, the supervisor, which model is the listen-back check, and
    /// every model it may load at its pinned revision.
    public static func arguments(socketFolder: URL, parent: Int32) -> [String] {
        [socketFolder.path, String(parent), AIVoiceListenBack.modelID]
            + AIVoiceModel.allCases.map { "\($0.id)=\($0.revision)" }
            + ["\(AIVoiceListenBack.modelID)=\(AIVoiceListenBack.revision)"]
    }
}
