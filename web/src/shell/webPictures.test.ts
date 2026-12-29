import { describe, expect, it } from 'vitest';
import { isPrivateHost, isWebPictureUrl, parseWebPictureUrl } from './webPictures';

describe('webPictures helpers', () => {
  it('accepts http(s) URLs with a host and rejects other schemes or bare paths', () => {
    expect(isWebPictureUrl('https://example.org/cat.jpg')).toBe(true);
    expect(isWebPictureUrl('HTTP://example.org/cat.jpg')).toBe(true);
    expect(parseWebPictureUrl('  https://example.org:8443/a.png  ')?.host).toBe(
      'example.org:8443',
    );
    expect(isWebPictureUrl('mailto:user@example.org')).toBe(false);
    expect(isWebPictureUrl('ftp://example.org/cat.jpg')).toBe(false);
    expect(isWebPictureUrl('data:image/png;base64,AAAA')).toBe(false);
    expect(isWebPictureUrl('javascript:alert(1)')).toBe(false);
    expect(isWebPictureUrl('file:///etc/passwd')).toBe(false);
    expect(isWebPictureUrl('assets/cat.jpg')).toBe(false);
    expect(isWebPictureUrl('')).toBe(false);
  });

  it('matches private-network hosts mirroring brulion-webpicture', () => {
    const privateHosts = [
      'localhost',
      'LOCALHOST.',
      'sub.localhost',
      'nas',
      'cam.local',
      'router.lan',
      'box.home',
      'printer.home.arpa',
      'api.internal',
      'wiki.intranet',
      'git.corp',
      'db.private',
      'host.localdomain',
      'router.fritz.box',
      '0.0.0.0',
      '0.1.2.3',
      '10.0.0.1',
      '10.255.255.254',
      '100.64.0.1',
      '100.127.255.254',
      '127.0.0.1',
      '127.255.255.254',
      '169.254.0.1',
      '172.16.0.1',
      '172.31.255.254',
      '192.168.0.1',
      '192.168.255.254',
      '[::]',
      '[::1]',
      '[0:0:0:0:0:0:0:1]',
      '[::ffff:127.0.0.1]',
      '[::ffff:7f00:1]',
      '[::ffff:192.168.1.5]',
      '[::ffff:c0a8:105]',
      '[fc00::1]',
      '[fd12:3456::1]',
      '[fe80::1]',
      '[fe80::1%25eth0]',
      '[fec0::1]',
    ];
    for (const host of privateHosts) {
      expect(isPrivateHost(host), `expected ${host} to be private`).toBe(true);
    }

    const publicHosts = [
      '',
      'example.com',
      'cdn.example.org',
      'notlocal.example',
      'my.local.example.org',
      '8.8.8.8',
      '100.63.255.255',
      '100.128.0.1',
      '172.15.255.255',
      '172.32.0.1',
      '192.167.255.255',
      '192.169.0.1',
      '[::ffff:8.8.8.8]',
      '[::ffff:808:808]',
      '[2001:4860:4860::8888]',
      '[fbff::1]',
      '[fe00::1]',
    ];
    for (const host of publicHosts) {
      expect(isPrivateHost(host), `expected ${host} to be public`).toBe(false);
    }
  });
});
