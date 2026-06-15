import React from 'react';
import { useToasts } from './toastStore';

export const ToastContainer: React.FC = () => {
  const list = useToasts();
  return (
    <div className="fixed bottom-4 right-4 z-50 space-y-2 max-w-sm">
      {list.map((t) => (
        <div
          key={t.id}
          className={`px-4 py-3 rounded shadow-lg border text-sm ${
            t.kind === 'error'
              ? 'bg-red-500/10 border-red-500/40 text-red-200'
              : t.kind === 'warning'
                ? 'bg-yellow-500/10 border-yellow-500/40 text-yellow-200'
                : t.kind === 'success'
                  ? 'bg-green-500/10 border-green-500/40 text-green-200'
                  : 'bg-gray-800 border-gray-700 text-gray-100'
          }`}
        >
          {t.message}
        </div>
      ))}
    </div>
  );
};
