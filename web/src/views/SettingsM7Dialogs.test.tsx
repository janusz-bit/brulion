import { fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';

const LIVE_PRIVACY_POLICY_URL = 'https://janusz-bit.github.io/brulion/privacy.html';
const DEAD_PRIVACY_POLICY_URL = 'https://github.com/janusz-bit/brulion/blob/main/PRIVACY.md';

const rpcMocks = vi.hoisted(() => ({
  openExternalUrl: vi.fn<(url: string) => Promise<void>>(),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  rpcMocks.openExternalUrl.mockImplementation((url) => actual.openExternalUrl(url));
  return {
    ...actual,
    openExternalUrl: rpcMocks.openExternalUrl,
  };
});

import { PrivacyPolicyModal } from './SettingsM7Dialogs';

describe('PrivacyPolicyModal', () => {
  const spyWindowOpen = () => vi.spyOn(window, 'open').mockImplementation(() => null);
  let windowOpenSpy: ReturnType<typeof spyWindowOpen>;

  beforeEach(() => {
    rpcMocks.openExternalUrl.mockClear();
    windowOpenSpy = spyWindowOpen();
    useAppStore.setState({ language: 'en' });
  });

  afterEach(() => {
    windowOpenSpy.mockRestore();
  });

  it('opens the live published privacy policy URL when clicking Full policy', () => {
    render(<PrivacyPolicyModal open onClose={vi.fn()} />);

    const modal = screen.getByTestId('privacy-policy-modal');
    const fullLink = within(modal).getByTestId('privacy-policy-full-link');
    expect(fullLink).toHaveTextContent('Full policy');

    fireEvent.click(fullLink);

    expect(rpcMocks.openExternalUrl).toHaveBeenCalledTimes(1);
    expect(rpcMocks.openExternalUrl).toHaveBeenCalledWith(LIVE_PRIVACY_POLICY_URL);
    expect(rpcMocks.openExternalUrl).not.toHaveBeenCalledWith(DEAD_PRIVACY_POLICY_URL);
    expect(windowOpenSpy).toHaveBeenCalledWith(
      LIVE_PRIVACY_POLICY_URL,
      '_blank',
      'noopener,noreferrer',
    );
  });

  it('opens the live privacy policy URL from the Polish dialog as well', () => {
    useAppStore.setState({ language: 'pl' });
    render(<PrivacyPolicyModal open onClose={vi.fn()} />);

    const modal = screen.getByTestId('privacy-policy-modal');
    expect(within(modal).getByRole('heading', { name: 'Prywatność' })).toBeInTheDocument();

    const fullLink = within(modal).getByTestId('privacy-policy-full-link');
    expect(fullLink).toHaveTextContent('Pełna polityka');

    fireEvent.click(fullLink);

    expect(rpcMocks.openExternalUrl).toHaveBeenCalledTimes(1);
    expect(rpcMocks.openExternalUrl).toHaveBeenCalledWith(LIVE_PRIVACY_POLICY_URL);
    expect(rpcMocks.openExternalUrl).not.toHaveBeenCalledWith(DEAD_PRIVACY_POLICY_URL);
  });

  it('invokes onClose when clicking Close and renders nothing when closed', () => {
    const onClose = vi.fn();
    const { rerender } = render(<PrivacyPolicyModal open onClose={onClose} />);

    fireEvent.click(screen.getByTestId('privacy-policy-close'));
    expect(onClose).toHaveBeenCalledTimes(1);

    rerender(<PrivacyPolicyModal open={false} onClose={onClose} />);
    expect(screen.queryByTestId('privacy-policy-modal')).not.toBeInTheDocument();
  });
});
