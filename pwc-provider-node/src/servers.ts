// The LOCAL and REMOTE servers of a Provider, and the loopback relay.
import { call, settle } from "./errors.ts";
import { native, type NativeLocalServer, type NativeLoopbackRelay, type NativeRemoteServer } from "./native.ts";
import { providers, type Provider } from "./provider.ts";
import type { PairedClient } from "./types.ts";

/** Keeps the Node.js process running while a server is open: the native library serves on its own threads. */
function keepAlive(): NodeJS.Timeout {
  return setInterval(() => {}, 2 ** 30);
}

/** Serves a Provider on a LOCAL endpoint (PWC-TRANSPORT-LOCAL-001) in the background until it is closed. */
export class LocalServer {
  /** LOCAL §3.1 provider identifier of the Rust library. */
  static readonly PROVIDER_ID = "pwc-provider";

  readonly #native: NativeLocalServer;
  readonly #alive = keepAlive();

  private constructor(n: NativeLocalServer) {
    this.#native = n;
  }

  /** The endpoint directory of LOCAL §3.2 for the current user; null on Windows, whose endpoints are pipes. */
  static defaultDirectory(): string | null {
    return native.defaultDirectory();
  }

  /**
   * Serves on `<directory>/<providerId>.sock` on macOS and Linux, creating or checking `directory`, which defaults
   * to `defaultDirectory()`; on Windows, which has no `directory`, on `\\.\pipe\pwc-<sid>-<providerId>` (LOCAL §3).
   * `providerId` defaults to `PROVIDER_ID`. Throws an `EndpointError` when the endpoint cannot be used.
   */
  static start(provider: Provider, options: { directory?: string; providerId?: string } = {}): LocalServer {
    const p = providers.get(provider)!;
    const id = options.providerId ?? LocalServer.PROVIDER_ID;
    return new LocalServer(call(() => native.NativeLocalServer.start(p, options.directory ?? null, id)));
  }

  /** The socket path, or the pipe name on Windows. */
  path(): string {
    return this.#native.path();
  }

  /** Stops accepting connections and removes the socket file. Open connections keep running. */
  async close(): Promise<void> {
    clearInterval(this.#alive);
    await this.#native.close();
  }
}

/**
 * Serves a Provider to Clients on other devices through Nostr relays (PWC-TRANSPORT-REMOTE-001) in the background
 * until it is closed. Keep at most one per Provider.
 */
export class RemoteServer {
  readonly #native: NativeRemoteServer;
  readonly #alive = keepAlive();

  private constructor(n: NativeRemoteServer) {
    this.#native = n;
  }

  /**
   * Serves the pairings in the Provider's state and lets it make new ones. `relays` are the relays the Provider
   * listens on for new pairings, at most 8: `wss:` URLs, or `ws:` URLs on a loopback host such as that of a
   * `LoopbackRelay`. An existing pairing keeps the relays it was made with. `providerId` defaults to
   * `LocalServer.PROVIDER_ID`. Throws a `RemoteError` of kind `INVALID_RELAY` for invalid relays.
   */
  static start(provider: Provider, relays: string[], options: { providerId?: string } = {}): RemoteServer {
    const p = providers.get(provider)!;
    const id = options.providerId ?? LocalServer.PROVIDER_ID;
    return new RemoteServer(call(() => native.NativeRemoteServer.start(p, id, relays)));
  }

  /**
   * Pairs with the Client whose `pwc-remote:` URI the User scanned or opened. The prompt handler receives a
   * `RemotePairingPrompt`; the Promise resolves once it is approved and the Client was told, and rejects with a
   * `RemoteError` when the pairing is refused, expires or cannot be delivered, or with an `Error` when the server
   * is closed meanwhile.
   */
  pair(uri: string): Promise<PairedClient> {
    return settle(() => this.#native.pair(uri));
  }

  /** Closes the relay connections. The pairings stay in the Provider's state for the next `start`. */
  close(): void {
    clearInterval(this.#alive);
    this.#native.close();
  }
}

/**
 * A relay on `127.0.0.1` for REMOTE Clients on the same computer, such as a browser extension (REMOTE §5.7), served
 * in the background until it is closed. It keeps no events and refuses web pages. Add its `url()` to the relays of
 * `RemoteServer.start`.
 */
export class LoopbackRelay {
  readonly #native: NativeLoopbackRelay;
  readonly #alive = keepAlive();

  private constructor(n: NativeLoopbackRelay) {
    this.#native = n;
  }

  /**
   * Listens on `127.0.0.1:port`; port 0 takes any free port. Rejects with a `RangeError` for an invalid port, and
   * with an `EndpointError` of kind `IO` when the port is taken.
   */
  static async start(port: number): Promise<LoopbackRelay> {
    if (!Number.isInteger(port) || port < 0 || port > 65535) {
      throw new RangeError(`invalid port: ${port}`);
    }
    return new LoopbackRelay(await settle(() => native.NativeLoopbackRelay.start(port)));
  }

  /** `ws://127.0.0.1:<port>`. */
  url(): string {
    return this.#native.url();
  }

  /** Stops listening and closes every connection; resolves once they are closed. */
  async close(): Promise<void> {
    clearInterval(this.#alive);
    await this.#native.close();
  }
}
