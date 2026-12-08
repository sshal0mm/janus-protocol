/**
 * Magic (magic.link): sign in with email or Google and get a Solana wallet, no extension needed.
 * Loaded on first use only, so wallet-extension users never download it. Uses the publishable
 * key (`NUXT_PUBLIC_MAGIC_KEY`), which is safe in the browser; the secret key never is.
 */
let magicP: Promise<any> | null = null;
let cachedKey = '';

/** Read once while inside a Nuxt setup context; later calls reuse it. */
export function readMagicKey(): string {
  if (cachedKey) return cachedKey;
  try {
    cachedKey = String(useRuntimeConfig()?.public?.magicKey || '');
  } catch {
    /* outside Nuxt (unit tests) */
  }
  return cachedKey;
}

export function magicEnabled(): boolean {
  return Boolean(readMagicKey());
}

export function getMagic(): Promise<any> {
  const key = readMagicKey();
  if (!key) return Promise.reject(new Error('Email and Google sign-in are not configured'));
  if (!magicP) {
    magicP = (async () => {
      const [{ Magic }, { SolanaExtension }, { OAuthExtension }] = await Promise.all([
        import('magic-sdk'),
        import('@magic-ext/solana'),
        import('@magic-ext/oauth2'),
      ]);
      return new Magic(key, {
        extensions: [new SolanaExtension({ rpcUrl: 'https://api.mainnet-beta.solana.com' }), new OAuthExtension()],
      });
    })();
    magicP.catch(() => (magicP = null));
  }
  return magicP;
}

/** The signed-in user's Solana address and a display label (their email when known). */
export async function magicAccount(magic: any): Promise<{ address: string; label: string }> {
  const info = await magic.user.getInfo();
  const address = info?.wallets?.solana?.publicAddress || info?.publicAddress;
  if (!address) throw new Error('Magic did not return a Solana address');
  return { address, label: info?.email || 'Magic wallet' };
}
