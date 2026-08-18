import React from 'react';
import { X } from 'lucide-react';
import { useToasts, dismissToast } from './toastStore';

const kindStyles: Record<string, string> = {
  error: 'border-err/40 text-err',
  warning: 'border-warn/40 text-warn',
  success: 'border-ok/40 text-ok',
  info: 'border-edge text-fg',
};

export const ToastContainer: React.FC = () => {
  const list = useToasts();
  return (
    <div className="fixed bottom-8 right-4 z-50 space-y-2 max-w-sm">
      {list.map((t) => (
        <div
          key={t.id}
          className={`flex items-center gap-3 bg-panel px-3.5 py-2.5 rounded-md shadow-xl border text-[12.5px] ${kindStyles[t.kind]}`}
        >
          <span className="flex-1">{t.message}</span>
          {t.action && (
            <button
              className="shrink-0 font-semibold text-accent hover:text-fg"
              onClick={() => {
                t.action?.onClick();
                dismissToast(t.id);
              }}
            >
              {t.action.label}
            </button>
          )}
          <button
            className="shrink-0 text-dim hover:text-fg"
            onClick={() => dismissToast(t.id)}
            title="Dismiss"
          >
            <X size={13} />
          </button>
        </div>
      ))}
    </div>
  );
};
