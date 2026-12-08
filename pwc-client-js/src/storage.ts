/** Where the library keeps its state, supplied by the application: keys start with `pwc/`, values are JSON. */
export interface Storage {
  get(key: string): Promise<string | undefined>;
  set(key: string, value: string): Promise<void>;
  delete(key: string): Promise<void>;
}
