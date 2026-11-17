// Fixture for the lint gate: this file is expected to FAIL `no-explicit-any`.
// It is excluded from the normal lint run and only used by ui/src/lint/lint.test.ts.
export function badParse(input: string): any {
  return JSON.parse(input);
}
