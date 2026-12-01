/**
 * Narrows fields of a generated IPC type (CCS-616), e.g. a Rust `String` that
 * only ever holds a few values, to a literal union.
 *
 * Every key of `O` has to exist on `T`: renaming the Rust field regenerates
 * `T` without that key and the refinement stops compiling, so a refined type
 * still follows the Rust shape.
 */
export type Refine<
  T,
  O extends { [K in keyof O]: K extends keyof T ? unknown : never },
> = Omit<T, keyof O> & O;
