// @vitest-environment jsdom
import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { ICON_STROKE } from '../tokens';
import { IconDefaults } from './IconDefaults';
import { Search } from '.';

describe('IconDefaults', () => {
  it('gives every icon below it the single token stroke width', () => {
    const { container } = render(
      <IconDefaults>
        <Search aria-hidden="true" />
      </IconDefaults>,
    );
    expect(container.querySelector('svg')?.getAttribute('stroke-width')).toBe(String(ICON_STROKE));
  });

  it('lets one icon override the default explicitly', () => {
    const { container } = render(
      <IconDefaults>
        <Search aria-hidden="true" strokeWidth={2} />
      </IconDefaults>,
    );
    expect(container.querySelector('svg')?.getAttribute('stroke-width')).toBe('2');
  });
});
