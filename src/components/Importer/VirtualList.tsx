import React, { useRef } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';

interface VirtualListProps<T> {
  items: T[];
  className: string;
  children: (item: T, index: number) => React.ReactNode;
}

export function VirtualList<T>({ items, className, children }: VirtualListProps<T>) {
  const viewport = useRef<HTMLDivElement>(null);
  const list = useVirtualizer({
    count: items.length,
    getScrollElement: () => viewport.current,
    estimateSize: () => 52,
    overscan: 8,
    gap: 4,
  });

  return (
    <div ref={viewport} className={className} role="list" tabIndex={0}>
      <div style={{ height: list.getTotalSize(), position: 'relative' }}>
        {list.getVirtualItems().map(({ index, start, key }) => (
          <div
            key={key}
            data-index={index}
            ref={list.measureElement}
            role="listitem"
            aria-posinset={index + 1}
            aria-setsize={items.length}
            className="absolute top-0 left-0 w-full"
            style={{ transform: `translateY(${start}px)` }}
          >
            {children(items[index], index)}
          </div>
        ))}
      </div>
    </div>
  );
}
