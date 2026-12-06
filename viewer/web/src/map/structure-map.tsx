type Bindings = typeof import("../../bindings/gosanja_map.js");
let loading: Promise<Bindings> | undefined;
export function loadMap() {
  loading ??= import("../../bindings/gosanja_map.js")
    .then(async (bindings) => {
      await bindings.default();
      return bindings;
    })
    .catch((error: unknown) => {
      loading = undefined;
      throw error;
    });
  return loading;
}

if (typeof window !== "undefined") void loadMap().catch(() => {});
