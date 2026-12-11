// The REMOTE transport.
import { call, settle } from "./errors";
import { NativeRemoteServer, type NativeRemoteServerInterface } from "./generated";
import { providers, type Provider } from "./provider";
import type * as T from "./types";

export type RemoteServerOptions = {
  /** The relays for new pairings: `wss:` URLs, or `ws:` URLs on a loopback host; 1 to 8. */
  relays: string[];
  /** Defaults to `pwc-provider`. */
  providerId?: string;
};

/** Serves a Provider over REMOTE: its existing pairings at once, new ones through `pair`. */
export class RemoteServer {
  private readonly native: NativeRemoteServerInterface;

  private constructor(native: NativeRemoteServerInterface) {
    this.native = native;
  }

  /** Throws `RemoteError` with kind `INVALID_RELAY` for an invalid relay list. */
  static start(provider: Provider, options: RemoteServerOptions): RemoteServer {
    const p = providers.get(provider)!;
    return new RemoteServer(
      call(() => NativeRemoteServer.start(p, options.providerId ?? "pwc-provider", options.relays)),
    );
  }

  /**
   * Pairs the Client of a pairing URI after the User approves the prompt. Rejects with `RemoteError`, or with
   * `Error("closed")` when the server is closed.
   */
  pair(uri: string): Promise<T.PairedClient> {
    return settle(() => this.native.pair(uri));
  }

  /** Stops serving. The pairings stay in the Provider's state for the next `start`. */
  close(): void {
    this.native.close();
  }
}
