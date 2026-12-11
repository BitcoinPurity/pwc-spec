// The sources compile against ES2022 only: React Native has neither the DOM nor Node.js.

declare const console: { error(...data: unknown[]): void };

// The player of the generated bindings, which installs its globals when it is imported.
declare module "@ubjs/react-native";
