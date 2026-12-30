// What palmor offers to JavaScript. Editors read this file, the app does not need it.
declare module "palmor" {
  /** Call a Rust function marked with `#[palmor::command]` */
  export function invoke<T = unknown>(command: string, args?: Record<string, unknown>): Promise<T>;
  /** Receive events that Rust sends with `emit`. Returns a function that stops it. */
  export function listen<T = unknown>(name: string, callback: (payload: T) => void): () => void;
  export function once<T = unknown>(name: string, callback: (payload: T) => void): () => void;
  /** Send an event to `App::listen` in Rust */
  export function emit(name: string, payload?: unknown): void;

  /** A long list that creates only the rows in view. `row` gets an old element to reuse. */
  export function list(
    box: Element,
    options: { count?: number; row: (index: number, old?: Element) => Element; overscan?: number },
  ): {
    count: number;
    /** Draw one row again, or all rows in view */
    refresh(index?: number): void;
    scrollTo(index: number): void;
    destroy(): void;
  };

  interface DialogOptions {
    title?: string;
    /** The folder to start in */
    folder?: string;
    /** `{ Pictures: ["png", "jpg"] }` */
    filters?: Record<string, string[]>;
  }
  /** The system's file dialogs. Files that the user chooses may be read and written. */
  export const dialog: {
    /** Empty when the user cancels */
    open(options?: DialogOptions & { multiple?: boolean; directory?: boolean }): Promise<string[]>;
    /** `null` when the user cancels */
    save(options?: DialogOptions & { name?: string }): Promise<string | null>;
  };

  /** Needs `Permissions::read` or `Permissions::write`, or a file chosen in a dialog */
  export const fs: {
    readText(path: string): Promise<string>;
    readBytes(path: string): Promise<ArrayBuffer>;
    write(path: string, data: string | ArrayBuffer | Uint8Array): Promise<void>;
  };

  /** Show a notification. Needs `Permissions::notifications`. */
  export function notify(title: string, body?: string): Promise<void>;
  /** Run a program. Needs `Permissions::run`. */
  export function run(
    program: string,
    args?: string[],
  ): Promise<{ code: number | null; stdout: string; stderr: string }>;

  export const appWindow: {
    setTitle(title: string): void;
    minimize(): void;
    toggleMaximize(): void;
    close(): void;
    startDragging(): void;
    setDecorations(on: boolean): void;
  };
}
