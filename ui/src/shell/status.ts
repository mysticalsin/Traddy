import { type RpcError, useAction, useQuery } from "@/api";
import type { SystemStatus } from "@/api/types/SystemStatus";

export interface ShellStatus {
  status: SystemStatus | undefined;
  error: RpcError | undefined;
  /** True once the engine has made the change. */
  setKill: (engage: boolean, reason: string) => Promise<boolean>;
  busy: boolean;
  killError: RpcError | undefined;
}

/** The engine's own account of itself, asked again every five seconds, and the kill switch. */
export function useShellStatus(): ShellStatus {
  const query = useQuery("system.status", {}, { every: 5000 });
  const kill = useAction("system.kill");
  return {
    status: query.data,
    error: query.error,
    setKill: async (engage, reason) => (await kill.run({ engage, reason })) !== undefined,
    busy: kill.busy,
    killError: kill.error,
  };
}

/** The zone times are shown in: the one from Preferences, or this computer's own. */
// Asking the browser is slow, and the answer does not change while a page is open.
const COMPUTER_ZONE = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";

export function useDisplayZone(): string {
  const { data } = useQuery("settings.get", {});
  return data?.display_zone || COMPUTER_ZONE;
}
