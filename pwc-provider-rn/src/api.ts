// The interface of the package, without the React Native player: the tests load it on Node.js.
export type { WalletBackend } from "./backend";
export { PwcError, RemoteError, StateError, type RemoteErrorKind, type StateErrorKind } from "./errors";
export { MemoryBackend } from "./memory";
export {
  MessageSignPrompt,
  PermissionPrompt,
  PsbtSignPrompt,
  RemotePairingPrompt,
  type Prompt,
  type PromptHandler,
} from "./prompts";
export { defaultConfig, Provider, type ProviderOptions } from "./provider";
export { RemoteServer, type RemoteServerOptions } from "./remote";
export type * from "./types";
