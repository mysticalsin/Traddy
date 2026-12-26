import { Plus } from "@phosphor-icons/react/Plus";
import { X } from "@phosphor-icons/react/X";
import { type StrategySpec, useQuery } from "@/api";
import { Button, errorText, IconButton, Menu, NumberInput, SkeletonLines } from "@/kit";
import { cx } from "@/lib/cx";
import { formatQuantity } from "@/lib/format";
import { type AxisDraft, axisValues, combinations, MOST_AXES, MOST_COMBINATIONS, newAxis } from "./draft";
import s from "./NewExperiment.module.css";

/** Up to three numbers of the strategy, each with a range to try. */
export function SweepBuilder({ strategy, sweep, onChange }: { strategy: StrategySpec; sweep: AxisDraft[]; onChange: (next: AxisDraft[]) => void }) {
  const numbers = useQuery("strategy.numbers", { spec: strategy }, { live: false });
  if (numbers.error)
    return (
      <p className={s.problem} role="alert">
        The numbers of this strategy could not be read. {errorText(numbers.error)} <Button size="sm" onClick={numbers.refetch}>Try again</Button>
      </p>
    );
  if (!numbers.data) return <SkeletonLines lines={2} />;
  const free = numbers.data.filter((n) => !sweep.some((a) => a.path === n.path));
  const total = combinations(sweep);
  const change = (path: string, part: Partial<AxisDraft>) => onChange(sweep.map((a) => (a.path === path ? { ...a, ...part } : a)));
  return (
    <div className={s.sweep}>
      {sweep.map((a) => {
        const values = axisValues(a);
        const step = a.step ?? 1;
        const now = numbers.data?.find((n) => n.path === a.path)?.values[0];
        return (
          <div key={a.path} className={s.axis} role="group" aria-label={a.label}>
            <div className={s.axisHead}>
              <b>{a.label}</b>
              <span className="num">now {formatQuantity(now, 4)}</span>
              <IconButton size="sm" label={`Stop sweeping ${a.label}`} icon={<X weight="light" size={14} />} onClick={() => onChange(sweep.filter((x) => x.path !== a.path))} />
            </div>
            <div className={s.range}>
              <label>
                From
                <NumberInput label={`${a.label}, from`} value={a.from} step={step} onChange={(from) => change(a.path, { from })} />
              </label>
              <label>
                To
                <NumberInput label={`${a.label}, to`} value={a.to} step={step} onChange={(to) => change(a.path, { to })} />
              </label>
              <label>
                Step
                <NumberInput label={`${a.label}, step`} value={a.step} step={step} min={0} onChange={(v) => change(a.path, { step: v })} />
              </label>
            </div>
            {values ? (
              <ul className={cx(s.values, "num")} aria-label={`${values.length} values to try`}>
                {values.slice(0, 24).map((v) => (
                  <li key={v} className={v === now ? s.asWritten : undefined}>
                    {formatQuantity(v, 6)}
                  </li>
                ))}
                {values.length > 24 && <li>and {values.length - 24} more</li>}
              </ul>
            ) : (
              <p className={s.problem}>Enter a start, an end that is not below it, and a step above zero.</p>
            )}
          </div>
        );
      })}
      <div className={s.sweepFoot}>
        {sweep.length < MOST_AXES && free.length > 0 && (
          <Menu
            label="Number to sweep"
            trigger={<Button icon={<Plus weight="light" size={16} />}>{sweep.length ? "Add another number" : "Add a number to sweep"}</Button>}
            items={free.map((n) => ({ label: n.label, hint: `now ${formatQuantity(n.values[0], 4)}`, onSelect: () => onChange([...sweep, newAxis(n)]) }))}
          />
        )}
        <span className={cx(s.note, "num")} role="status">
          {numbers.data.length === 0
            ? "This strategy has no number that can be swept."
            : sweep.length === 0
              ? "No sweep: the strategy runs once, exactly as written."
              : total === null
                ? "Complete the ranges to see how many combinations they make."
                : `${sweep.map((a) => axisValues(a)?.length).join(" × ")}${sweep.length > 1 ? ` = ${total.toLocaleString("en-US")}` : ""} ${total === 1 ? "combination" : "combinations"}${total > MOST_COMBINATIONS ? `. At most ${MOST_COMBINATIONS} are allowed.` : sweep.length === MOST_AXES ? ". Three numbers is the limit." : ""}`}
        </span>
      </div>
    </div>
  );
}
