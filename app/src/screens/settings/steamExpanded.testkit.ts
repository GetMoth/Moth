import { fixtureApi } from "../../api/fixture";
import type { Overrides } from "../../testApp";

export function steamExpanded(): Overrides {
  const base = fixtureApi();
  return {
    disconnectStore: (store) => base.disconnectStore(store),
    getSettingsView: async () => {
      const view = await base.getSettingsView();
      const field = view.stores.rows.find((r) => r.id === "steam")?.key_field;
      if (field) field.saved = false;
      return view;
    },
  };
}
