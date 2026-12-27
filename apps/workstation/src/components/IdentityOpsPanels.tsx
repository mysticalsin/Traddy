import React, { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import { ToggleSwitch } from "./AgentlyPrimitives";

/**
 * Enterprise identity & operations panels: JWKS key ring, SCIM 2.0 provisioning,
 * tenant directory / lifecycle, and the per-tenant W3C trace waterfall.
 *
 * Every panel renders only what the supervisor returns. Permission failures (403) render
 * as an explicit "not permitted for this role" state rather than hidden UI, so operators
 * can see what exists without being able to act on it.
 */

interface IdentityOpsPanelsProps {
  onToast?: (msg: string, tone?: "ok" | "warn" | "danger") => void;
}

type Loadable<T> = { data: T | null; error: string };

const empty = <T,>(): Loadable<T> => ({ data: null, error: "" });

function errText(e: unknown): string {
  const msg = e instanceof Error ? e.message : String(e);
  return /\b403\b|forbidden|permission|not permitted/i.test(msg) ? "Not permitted for this role." : msg.slice(0, 160);
}

function fmtUs(us: number): string {
  if (!Number.isFinite(us)) return "—";
  return us >= 1000 ? `${(us / 1000).toFixed(us >= 100_000 ? 0 : 1)} ms` : `${Math.round(us)} µs`;
}

function fmtTime(ms?: number | null): string {
  if (!ms) return "—";
  try {
    return new Date(ms).toISOString().replace("T", " ").slice(0, 19) + "Z";
  } catch {
    return "—";
  }
}

const LIFECYCLE_NEXT: Record<string, string[]> = {
  PROVISIONING: ["ACTIVE"],
  ACTIVE: ["SUSPENDED", "OFFBOARDING"],
  SUSPENDED: ["ACTIVE", "OFFBOARDING"],
  OFFBOARDING: [],
  CRYPTO_SHREDDED: [],
  PURGED: [],
};

export const IdentityOpsPanels: React.FC<IdentityOpsPanelsProps> = ({ onToast }) => {
  const [jwks, setJwks] = useState<Loadable<any>>(() => ({ data: api.peek("/api/v1/auth/jwks") ?? null, error: "" }));
  const [users, setUsers] = useState<Loadable<any[]>>(() => ({
    data: api.peek("/api/v1/scim/v2/Users")?.Resources ?? null,
    error: "",
  }));
  const [groups, setGroups] = useState<Loadable<any[]>>(() => ({
    data: api.peek("/api/v1/scim/v2/Groups")?.Resources ?? null,
    error: "",
  }));
  const [tenants, setTenants] = useState<Loadable<any>>(() => ({
    data: api.peek("/api/v1/tenants") ?? null,
    error: "",
  }));
  const [traces, setTraces] = useState<Loadable<any>>(() => ({
    data: api.peek("/api/v1/telemetry/traces?limit=120") ?? null,
    error: "",
  }));
  const [newUser, setNewUser] = useState("");
  const [newEmail, setNewEmail] = useState("");
  const [busy, setBusy] = useState(false);

  const toast = (m: string, t: "ok" | "warn" | "danger" = "ok") => onToast?.(m, t);

  const refresh = useCallback(async () => {
    const settle = async <T,>(p: Promise<T>, set: (v: Loadable<T>) => void) => {
      try {
        set({ data: await p, error: "" });
      } catch (e) {
        set({ data: null, error: errText(e) });
      }
    };
    await Promise.all([
      settle(api.jwksSummary(), setJwks),
      settle(
        api.scimListUsers().then((r: any) => (r?.Resources || []) as any[]),
        setUsers,
      ),
      settle(
        api.scimListGroups().then((r: any) => (r?.Resources || []) as any[]),
        setGroups,
      ),
      settle(api.listTenants(), setTenants),
      settle(api.traces(120), setTraces),
    ]);
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  const run = async (label: string, fn: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await fn();
      toast(label, "ok");
    } catch (e) {
      toast(`${label} failed: ${errText(e)}`, "danger");
    } finally {
      setBusy(false);
      refresh();
    }
  };

  const spans: any[] = traces.data?.spans || [];
  const maxDur = Math.max(1, ...spans.map((s) => Number(s.duration_us || 0)));

  return (
    <>
      <div className="grid-2">
        {/* JWKS key ring */}
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">JWKS Signing Key Ring</h2>
            <span className="tag mono">EdDSA · kid rotation</span>
          </div>
          {jwks.error ? (
            <p className="text-muted" style={{ fontSize: 12, margin: 0 }}>{jwks.error}</p>
          ) : (
            <>
              <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap", gap: 8 }}>
                <span className="text-muted mono" style={{ fontSize: 11 }}>
                  Public document: {jwks.data?.jwks_uri || "/.well-known/jwks.json"} · static verifier{" "}
                  {jwks.data?.static_verifier_configured ? "configured" : "not configured"}
                </span>
                <button
                  className="btn small"
                  disabled={busy || !jwks.data?.can_rotate}
                  title={
                    jwks.data?.can_rotate
                      ? "Generate a new active key; the previous key retires after a 1h grace window"
                      : "Rotation requires SuperAdmin in pooled SaaS, TenantAdmin otherwise"
                  }
                  onClick={() => run("JWKS key rotated", () => api.rotateJwks(3600))}
                >
                  Rotate Key
                </button>
              </div>
              <div className="table-wrap">
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>kid</th>
                      <th>Status</th>
                      <th>Source</th>
                      <th>Retires</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(jwks.data?.keys || []).length === 0 ? (
                      <tr>
                        <td colSpan={4} className="text-muted">
                          No ring keys yet. Legacy static verifier remains authoritative.
                        </td>
                      </tr>
                    ) : (
                      (jwks.data?.keys || []).map((k: any) => (
                        <tr key={k.kid}>
                          <td className="mono" style={{ fontSize: 10.5 }} title={k.kid}>
                            {String(k.kid).slice(0, 18)}
                          </td>
                          <td>
                            <span
                              className={`tag mono ${
                                k.status === "ACTIVE" ? "ok" : k.status === "RETIRING" ? "warn" : ""
                              }`}
                            >
                              {k.status}
                            </span>
                          </td>
                          <td className="mono" style={{ fontSize: 10.5 }}>{k.source}</td>
                          <td className="mono" style={{ fontSize: 10.5 }}>{fmtTime(k.retire_after_ms)}</td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </>
          )}
        </div>

        {/* SCIM provisioning */}
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">SCIM 2.0 Provisioning</h2>
            <span className="tag mono">
              {users.data ? `${users.data.length} users · ${groups.data?.length ?? 0} groups` : "RFC 7643/7644"}
            </span>
          </div>
          {users.error ? (
            <p className="text-muted" style={{ fontSize: 12, margin: 0 }}>{users.error}</p>
          ) : (
            <>
              <form
                className="row"
                style={{ flexWrap: "wrap", gap: 8 }}
                onSubmit={(e) => {
                  e.preventDefault();
                  const u = newUser.trim();
                  if (!u) return;
                  run(`SCIM user ${u} provisioned`, () => api.scimCreateUser(u, newEmail.trim() || undefined)).then(
                    () => {
                      setNewUser("");
                      setNewEmail("");
                    },
                  );
                }}
              >
                <input
                  aria-label="SCIM userName"
                  className="input"
                  style={{ flex: 1, minWidth: 130 }}
                  placeholder="userName"
                  value={newUser}
                  maxLength={128}
                  onChange={(e) => setNewUser(e.target.value)}
                />
                <input
                  aria-label="SCIM email"
                  className="input"
                  style={{ flex: 1, minWidth: 150 }}
                  placeholder="email (optional)"
                  value={newEmail}
                  maxLength={254}
                  onChange={(e) => setNewEmail(e.target.value)}
                />
                <button className="btn primary small" type="submit" disabled={busy || !newUser.trim()}>
                  Provision
                </button>
              </form>
              <div className="table-wrap">
                <table className="compact-table">
                  <thead>
                    <tr>
                      <th>userName</th>
                      <th>Email</th>
                      <th>Roles</th>
                      <th>Active</th>
                    </tr>
                  </thead>
                  <tbody>
                    {(users.data || []).length === 0 ? (
                      <tr>
                        <td colSpan={4} className="text-muted">
                          No SCIM-provisioned users in this tenant.
                        </td>
                      </tr>
                    ) : (
                      (users.data || []).map((u: any) => (
                        <tr key={u.id}>
                          <td className="mono" style={{ fontSize: 11 }}>{u.userName}</td>
                          <td style={{ fontSize: 11, maxWidth: 160, overflow: "hidden", textOverflow: "ellipsis" }}>
                            {u.emails?.[0]?.value || "—"}
                          </td>
                          <td className="mono" style={{ fontSize: 10.5 }}>
                            {(u.roles || []).map((r: any) => r.value).join(", ") || "—"}
                          </td>
                          <td>
                            <ToggleSwitch
                              checked={Boolean(u.active)}
                              disabled={busy}
                              title={u.active ? "Deactivate: revokes API keys, JWTs and live sockets" : "Reactivate"}
                              onChange={(next) =>
                                run(`${u.userName} ${next ? "reactivated" : "deactivated"}`, () =>
                                  api.scimSetActive(u.id, next),
                                )
                              }
                            />
                          </td>
                        </tr>
                      ))
                    )}
                  </tbody>
                </table>
              </div>
            </>
          )}
        </div>
      </div>

      <div className="grid-2">
        {/* Tenant directory */}
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Tenant Directory & Lifecycle</h2>
            <span className="tag mono">{tenants.data?.scope || "—"}</span>
          </div>
          {tenants.error ? (
            <p className="text-muted" style={{ fontSize: 12, margin: 0 }}>{tenants.error}</p>
          ) : (
            <div className="table-wrap">
              <table className="compact-table">
                <thead>
                  <tr>
                    <th>Tenant</th>
                    <th>Tier</th>
                    <th>State</th>
                    <th>Transition</th>
                  </tr>
                </thead>
                <tbody>
                  {(tenants.data?.tenants || []).length === 0 ? (
                    <tr>
                      <td colSpan={4} className="text-muted">
                        No tenant records registered ({tenants.data?.deployment_mode || "unknown mode"}).
                      </td>
                    </tr>
                  ) : (
                    (tenants.data?.tenants || []).map((t: any) => {
                      const next = LIFECYCLE_NEXT[t.state] || [];
                      const canAct = tenants.data?.scope === "ALL_TENANTS";
                      return (
                        <tr key={t.tenant_id}>
                          <td className="mono" style={{ fontSize: 11 }} title={t.display_name}>
                            {t.tenant_id}
                          </td>
                          <td className="mono" style={{ fontSize: 10.5 }}>{t.tier}</td>
                          <td>
                            <span
                              className={`tag mono ${
                                t.state === "ACTIVE" ? "ok" : t.state === "SUSPENDED" ? "warn" : ""
                              }`}
                            >
                              {t.state}
                            </span>
                          </td>
                          <td>
                            {canAct && next.length > 0 ? (
                              <div className="row" style={{ gap: 4 }}>
                                {next.map((s) => (
                                  <button
                                    key={s}
                                    className={`btn small ${s === "OFFBOARDING" ? "danger" : ""}`}
                                    disabled={busy}
                                    onClick={() =>
                                      run(`${t.tenant_id} → ${s}`, () => api.setTenantLifecycle(t.tenant_id, s))
                                    }
                                  >
                                    {s === "ACTIVE" ? "Activate" : s === "SUSPENDED" ? "Suspend" : "Offboard"}
                                  </button>
                                ))}
                              </div>
                            ) : (
                              <span className="text-muted" style={{ fontSize: 11 }}>
                                {canAct ? "Terminal" : "SuperAdmin only"}
                              </span>
                            )}
                          </td>
                        </tr>
                      );
                    })
                  )}
                </tbody>
              </table>
            </div>
          )}
        </div>

        {/* Trace waterfall */}
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Request Traces</h2>
            <span className="tag mono">
              {traces.data
                ? `p50 ${fmtUs(traces.data.p50_us)} · p95 ${fmtUs(traces.data.p95_us)} · p99 ${fmtUs(
                    traces.data.p99_us,
                  )}`
                : "W3C traceparent"}
            </span>
          </div>
          {traces.error ? (
            <p className="text-muted" style={{ fontSize: 12, margin: 0 }}>{traces.error}</p>
          ) : spans.length === 0 ? (
            <p className="text-muted" style={{ fontSize: 12, margin: 0 }}>No spans recorded for this tenant yet.</p>
          ) : (
            <>
              <div className="ag-trace-pipeline" style={{ maxHeight: 300, overflow: "auto" }}>
                {spans.slice(0, 40).map((s: any) => {
                  const tone = s.status >= 500 ? "danger" : s.status >= 400 ? "warn" : "ok";
                  const pct = Math.max(1.5, (Number(s.duration_us || 0) / maxDur) * 100);
                  return (
                    <div className="ag-trace-row" key={`${s.trace_id}-${s.span_id}`} title={`trace ${s.trace_id}`}>
                      <span
                        className="mono"
                        style={{ fontSize: 10.5, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}
                      >
                        <span className={tone === "ok" ? "text-muted" : tone === "warn" ? "text-warn" : "text-neg"}>
                          {s.status}
                        </span>{" "}
                        {s.method} {s.path}
                      </span>
                      <span className="ag-trace-span-track">
                        <span className={`ag-trace-span-bar ${tone}`} style={{ left: 0, width: `${pct}%` }} />
                      </span>
                      <span className="mono tnum" style={{ fontSize: 10.5, textAlign: "right" }}>
                        {fmtUs(Number(s.duration_us || 0))}
                      </span>
                    </div>
                  );
                })}
              </div>
              <span className="text-muted mono" style={{ fontSize: 10.5 }}>
                {traces.data?.returned} spans in tenant {traces.data?.tenant_id} · ring capacity {traces.data?.capacity} ·{" "}
                {traces.data?.server_errors} server errors
              </span>
            </>
          )}
        </div>
      </div>
    </>
  );
};
