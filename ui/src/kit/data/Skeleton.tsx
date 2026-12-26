import s from "./Skeleton.module.css";

/** One grey bar the size of what is coming. */
export function Skeleton({ width = "100%", height = 10 }: { width?: number | string; height?: number | string }) {
  return <span className={s.bar} style={{ width, height }} aria-hidden />;
}

const WIDTHS = ["72%", "94%", "58%", "86%", "44%", "78%"];

/** Uneven lines that stand in for a panel body. Panel uses it for its loading state. */
export function SkeletonLines({ lines = 4 }: { lines?: number }) {
  return (
    <div className={s.lines}>
      <span className="visually-hidden">Loading</span>
      {Array.from({ length: lines }, (_, i) => (
        <Skeleton key={i} width={WIDTHS[i % WIDTHS.length]} />
      ))}
    </div>
  );
}
