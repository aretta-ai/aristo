// @aristo assume("The runtime resolves supported identifiers")
export declare function resolve(id: string): Promise<URL>;

// @aristo assume("The package always returns a number")
export function size(): number;
