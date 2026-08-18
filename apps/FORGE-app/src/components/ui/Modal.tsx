import React, { useEffect } from 'react';
import { X } from 'lucide-react';

interface ModalProps {
  isOpen: boolean;
  onClose: () => void;
  title: string;
  /** Tailwind width class for the panel, e.g. "w-[480px]". */
  width?: string;
  children: React.ReactNode;
  footer?: React.ReactNode;
}

/** Shared modal chrome: dim overlay, panel, titled header with close
 *  button, optional footer. Closes on overlay click and Escape. */
export const Modal: React.FC<ModalProps> = ({
  isOpen,
  onClose,
  title,
  width = 'w-[480px]',
  children,
  footer,
}) => {
  useEffect(() => {
    if (!isOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [isOpen, onClose]);

  if (!isOpen) return null;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/60"
      onMouseDown={onClose}
    >
      <div
        className={`bg-panel border border-edge rounded-lg shadow-2xl ${width} max-w-[90vw] max-h-[85vh] flex flex-col`}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-5 py-3.5 border-b border-edge-soft">
          <h2 className="text-sm font-semibold text-fg">{title}</h2>
          <button onClick={onClose} className="p-1 text-dim hover:text-fg" title="Close">
            <X size={16} />
          </button>
        </div>
        <div className="flex-1 overflow-y-auto px-5 py-4">{children}</div>
        {footer && (
          <div className="px-5 py-3.5 border-t border-edge-soft flex items-center justify-end gap-2">
            {footer}
          </div>
        )}
      </div>
    </div>
  );
};
