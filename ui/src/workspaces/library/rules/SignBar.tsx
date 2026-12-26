import { type FormEvent, useEffect, useRef, useState } from "react";
import { type ReviewVerdict, type RuleCard, useAction, useQuery } from "@/api";
import { Button, errorText, Field, Row, Segmented, TextInput } from "@/kit";
import { formatDate } from "@/lib/format";
import { useDisplayZone } from "@/shell/status";
import { isExact, plural } from "../model";
import { StatusLabel } from "./StatusMark";
import s from "./rules.module.css";

export type Act = "approve" | "reject" | "review";

/** What has to be true before a person signs, said as counts and not as a verdict. */
function Standing({ card }: { card: RuleCard }) {
  const quotes = card.evidence.filter(isExact).length;
  const agree = card.reviews.filter((r) => r.verdict === "agree").length;
  const against = card.reviews.filter((r) => r.verdict === "disagree").length;
  return (
    <span className="num">
      {quotes === 0 ? "No exact quote" : plural(quotes, "exact quote")},{" "}
      {agree === 0 ? "no reviewer agrees yet" : `${plural(agree, "reviewer")} ${agree === 1 ? "agrees" : "agree"}`}
      {against > 0 && `, ${plural(against, "reviewer")} ${against === 1 ? "disagrees" : "disagree"}`}.
    </span>
  );
}

/** The line at the foot of a proof sheet where a person signs. Opens into a short form in place. */
export function SignBar({
  card,
  act,
  onAct,
  onDecided,
  blocked,
  next,
}: {
  card: RuleCard;
  act: Act | null;
  onAct: (a: Act | null) => void;
  onDecided: (card: RuleCard) => void;
  blocked: boolean;
  next?: { label: string; run: () => void };
}) {
  const zone = useDisplayZone();
  const settings = useQuery("settings.get", {});
  const saveName = useAction("settings.set", { quiet: true });
  const decide = useAction("library.decide");
  const review = useAction("library.review");
  const [name, setName] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [verdict, setVerdict] = useState<ReviewVerdict>("agree");
  const [missing, setMissing] = useState(false);
  const box = useRef<HTMLFormElement>(null);
  const who = name ?? settings.data?.reviewer_name ?? "";
  const failure = decide.error ?? review.error ?? saveName.error;
  const busy = decide.busy || review.busy || saveName.busy;

  useEffect(() => {
    setNote("");
    setMissing(false);
    decide.clear();
    review.clear();
    saveName.clear();
    if (!act) return;
    const inputs = [...(box.current?.querySelectorAll<HTMLInputElement>("input[type=text], input:not([type])") ?? [])];
    (inputs.find((i) => !i.value) ?? inputs.at(-1))?.focus();
    // Only when the form opens or changes, not when the actions change identity.
  }, [act, card.id]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const reviewer = who.trim();
    if (!reviewer || (!note.trim() && !(act === "review" && verdict === "agree"))) return setMissing(true);
    if (act === "review") {
      const done = await review.run({ id: card.id, reviewer, verdict, note: note.trim() });
      if (!done) return;
      return onAct(null);
    }
    if (reviewer !== settings.data?.reviewer_name && !(await saveName.run({ reviewer_name: reviewer }))) return;
    const done = await decide.run({ id: card.id, approve: act === "approve", note: note.trim() });
    if (!done) return;
    onAct(null);
    onDecided(done);
  };

  const last = card.history.at(-1);
  if (!act)
    return (
      <div className={s.sign}>
        <div className={s.signWords} role="status">
          <StatusLabel status={card.status} large />
          <span className={s.muted}>
            {card.status === "approved" && last ? (
              `Version ${card.version}, decided ${formatDate(last.at, zone)}.`
            ) : card.status === "superseded" ? (
              "It was replaced and is closed."
            ) : blocked ? (
              "Save or put back the changed settings first."
            ) : (
              <Standing card={card} />
            )}
          </span>
        </div>
        {card.status !== "superseded" && (
          <Row gap={2} wrap>
            {next && (
              <Button variant="quiet" onClick={next.run}>
                {next.label}
              </Button>
            )}
            <Button disabled={blocked} onClick={() => onAct("review")}>
              Add a review
            </Button>
            {card.status !== "rejected" && (
              <Button disabled={blocked} onClick={() => onAct("reject")}>
                {card.status === "approved" ? "Withdraw approval" : "Reject"}
              </Button>
            )}
            {card.status !== "approved" && (
              <Button variant="primary" disabled={blocked} onClick={() => onAct("approve")}>
                Approve
              </Button>
            )}
          </Row>
        )}
      </div>
    );
  const stops = act === "reject" && card.gates_proposals && card.status === "approved";
  return (
    <form
      ref={box}
      className={s.signForm}
      onSubmit={submit}
      aria-label={act === "review" ? "Add a review" : act === "approve" ? "Approve this rule" : "Reject this rule"}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        onAct(null);
      }}
    >
      <p className={s.signTitle}>
        <strong>
          {act === "review" ? "Review" : act === "approve" ? "Approve" : card.status === "approved" ? "Withdraw the approval of" : "Reject"} “{card.title}”, version {card.version}
        </strong>
        <span className={s.muted}>
          {act === "review" ? (
            "A review is an opinion. It does not approve anything."
          ) : stops ? (
            "Paper proposals stop at once."
          ) : (
            <>
              <Standing card={card} /> {act === "approve" && "The card will carry a mark for whatever is missing."}
            </>
          )}
        </span>
      </p>
      <div className={s.signFields}>
        {act === "review" && (
          <Field label="Opinion">
            <Segmented
              value={verdict}
              onChange={setVerdict}
              options={[
                { value: "agree", label: "Agree" },
                { value: "unsure", label: "Unsure" },
                { value: "disagree", label: "Disagree" },
              ]}
            />
          </Field>
        )}
        <Field label="Your name" error={missing && !who.trim() ? "Enter who decides." : null}>
          <TextInput value={who} onChange={setName} autoComplete="off" />
        </Field>
        <div className={s.signReason}>
          <Field
            label={act === "review" ? (verdict === "agree" ? "Note" : "What is in doubt") : "Reason"}
            optional={act === "review" && verdict === "agree"}
            error={missing && !note.trim() && !(act === "review" && verdict === "agree") ? "Write one sentence, so it can be checked later." : null}
          >
            <TextInput value={note} onChange={setNote} autoComplete="off" />
          </Field>
        </div>
        <div className={s.signButtons}>
          <Button onClick={() => onAct(null)}>Cancel</Button>
          <Button variant={act === "reject" ? "danger" : "primary"} type="submit" busy={busy}>
            {act === "review" ? "Record review" : act === "approve" ? "Approve rule" : card.status === "approved" ? "Withdraw approval" : "Reject rule"}
          </Button>
        </div>
      </div>
      {failure && (
        <p className={s.failed} role="alert">
          {errorText(failure)}
        </p>
      )}
    </form>
  );
}
