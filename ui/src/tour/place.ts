interface Size {
  width: number;
  height: number;
}
interface Box extends Size {
  x: number;
  y: number;
}

const GAP = 16;
const EDGE = 12;

/** Where the card goes: beside its target on the side with room, and never over it when that can be avoided.
 *  Without a target it rests in the lower right corner. */
export function placeCard(target: Box | null, card: Size, screen: Size): { left: number; top: number } {
  const maxLeft = Math.max(EDGE, screen.width - card.width - EDGE);
  const maxTop = Math.max(EDGE, screen.height - card.height - EDGE);
  const clamp = (v: number, max: number) => Math.min(max, Math.max(EDGE, v));
  if (!target) return { left: maxLeft, top: maxTop };
  const right = target.x + target.width;
  const bottom = target.y + target.height;
  const below = bottom + GAP + card.height + EDGE <= screen.height;
  const above = target.y - GAP - card.height >= EDGE;
  const after = right + GAP + card.width + EDGE <= screen.width;
  const ahead = target.x - GAP - card.width >= EDGE;
  if (after && target.width < screen.width / 3) return { left: right + GAP, top: clamp(target.y, maxTop) };
  if (below) return { left: clamp(target.x, maxLeft), top: bottom + GAP };
  if (above) return { left: clamp(target.x, maxLeft), top: target.y - GAP - card.height };
  if (after) return { left: right + GAP, top: clamp(target.y, maxTop) };
  if (ahead) return { left: target.x - GAP - card.width, top: clamp(target.y, maxTop) };
  // The target fills the screen: sit in its lower right corner.
  return { left: maxLeft, top: maxTop };
}

/** A frame a little larger than its target that stays on the screen, so all four sides show. */
export function ringAround(target: Box, width: number, height: number): { left: number; top: number; width: number; height: number } {
  const left = Math.max(2, target.x - 5);
  const top = Math.max(2, target.y - 5);
  return { left, top, width: Math.min(width - 2, target.x + target.width + 5) - left, height: Math.min(height - 2, target.y + target.height + 5) - top };
}
