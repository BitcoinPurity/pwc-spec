// The package's entry on React Native. The player must be a direct dependency of the app: autolinking reads only
// the app's package.json.
import "@ubjs/react-native";

// Imports are hoisted: the guard runs after the bindings were initialized and before any of them opens the library.
if (typeof (globalThis as { uniffi?: unknown }).uniffi === "undefined") {
  throw new Error("@ubjs/react-native must be a direct dependency of the app; add it and re-run pod install");
}

export * from "./api";
