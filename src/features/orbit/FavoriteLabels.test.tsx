// @vitest-environment jsdom
import { cleanup, render } from '@testing-library/react';
import { createRef } from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { FavoriteLabels } from './FavoriteLabels';

afterEach(cleanup);

describe('FavoriteLabels', () => {
  it('renders nothing when there are no favorites', () => {
    const refs = createRef<Map<string, HTMLSpanElement>>() as { current: Map<string, HTMLSpanElement> };
    refs.current = new Map();
    const { container } = render(<FavoriteLabels labels={[]} labelRefs={refs} />);
    expect(container.firstChild).toBeNull();
  });

  it('registers one span per label, hidden from assistive tech, with the title outside the DOM text', () => {
    const refs = { current: new Map<string, HTMLSpanElement>() };
    const { getByTestId, unmount } = render(
      <FavoriteLabels labels={[{ id: 'apps:one', title: 'Solo' }]} labelRefs={refs} />,
    );
    const group = getByTestId('favorite-labels');
    expect(group.getAttribute('aria-hidden')).toBe('true');
    expect(group.textContent).toBe('');
    expect(refs.current.get('apps:one')?.dataset['label']).toBe('Solo');
    unmount();
    expect(refs.current.size).toBe(0);
  });
});
