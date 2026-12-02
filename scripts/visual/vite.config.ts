import { realpathSync } from "node:fs";
import base from "../../app/vite.config";

export default {
  ...base,
  server: { ...base.server, port: Number(process.env.AUDIT_PORT ?? 1421), strictPort: true, fs: { allow: [".", realpathSync("node_modules")] } },
};
