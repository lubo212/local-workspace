import { Mic } from "lucide-react";
import { UI_COPY } from "@goosefs/types";

type VoiceMicButtonProps = {
  disabled: boolean;
  onClick: () => void;
};

export default function VoiceMicButton({ disabled, onClick }: VoiceMicButtonProps) {
  return (
    <button
      type="button"
      className="qa-attach qa-mic"
      aria-label={UI_COPY.qaMic}
      disabled={disabled}
      onClick={onClick}
    >
      <Mic size={16} />
    </button>
  );
}
