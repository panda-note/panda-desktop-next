// Original Panda Note brand mark (copied from panda-desktop resources/linux/panda.png).

import { Image } from "nsh";
import pandaIcon from "../assets/panda.png";

/** App / window brand mark from the original GPUI Panda Note icon. */
export function PandaBrand(props: { size?: number; class?: string }) {
  const size = props.size ?? 20;
  return (
    <Image
      src={pandaIcon}
      fadeDuration={0}
      accessibilityLabel="Panda Note"
      class={props.class ?? "shrink-0 rounded-(--radius)"}
      style={{ width: size, height: size }}
    />
  );
}
