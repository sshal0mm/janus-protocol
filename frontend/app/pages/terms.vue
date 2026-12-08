<script setup lang="ts">
import LegalDoc from '../components/LegalDoc.vue';
import { LEGAL_UPDATED, contactText } from '../composables/useLegal';

useHead({ title: 'Terms of Use · Janus' });

const sections = [
  { id: 'agreement', label: 'Agreement' },
  { id: 'what-janus-is', label: 'What Janus Is' },
  { id: 'eligibility', label: 'Who Can Use Janus' },
  { id: 'wallet', label: 'Your Wallet and Shield' },
  { id: 'trading', label: 'Trading on Janus' },
  { id: 'risks', label: 'Risks' },
  { id: 'fees', label: 'Fees' },
  { id: 'conduct', label: 'Acceptable Use' },
  { id: 'comments', label: 'Comments' },
  { id: 'third-parties', label: 'Third-Party Services' },
  { id: 'early', label: 'Early Software' },
  { id: 'disclaimers', label: 'Disclaimers' },
  { id: 'liability', label: 'Limits of Liability' },
  { id: 'changes', label: 'Changes and Ending Access' },
  { id: 'contact', label: 'Contact' },
];
</script>

<template>
  <LegalDoc title="Terms of Use" :updated="LEGAL_UPDATED" :sections="sections">
    <section id="agreement">
      <h2>1. Agreement</h2>
      <p>
        These Terms of Use ("Terms") govern your use of the Janus website, app and related services ("Janus", "we", "us"). By connecting a wallet,
        signing in, or otherwise using Janus, you agree to these Terms and to our <NuxtLink to="/privacy">Privacy Policy</NuxtLink>. If you don't
        agree, don't use Janus.
      </p>
    </section>

    <section id="what-janus-is">
      <h2>2. What Janus Is</h2>
      <p>
        Janus is a non-custodial interface for trading prediction markets and perpetual futures ("perps") on Solana. It does not run its own
        exchange. Orders you place through Janus are filled by independent venues: prediction markets through <strong>World</strong> and
        <strong>Jupiter</strong>, and perps through <strong>Phoenix</strong>.
      </p>
      <p>
        What Janus adds is privacy. Your trades are placed from a <strong>Shield</strong>, a separate Solana address that is funded through the
        <strong>Privacy Cash</strong> pool, so that your trades are not linked on-chain to your main wallet.
      </p>
      <p class="callout">
        Janus never holds your funds and cannot move them without your signature. We are not a broker, exchange, bank, custodian or financial
        adviser.
      </p>
    </section>

    <section id="eligibility">
      <h2>3. Who Can Use Janus</h2>
      <p>To use Janus you must:</p>
      <ul>
        <li>be at least 18 years old, and old enough to enter a binding agreement where you live;</li>
        <li>not be a person or entity named on a sanctions list, or located in a country or region under comprehensive sanctions;</li>
        <li>
          not be in a place where trading prediction markets, perps or crypto assets is prohibited for you. This includes places where the venues
          that fill your orders restrict access;
        </li>
        <li>use Janus only for yourself, not on behalf of someone else without their permission.</li>
      </ul>
      <p>
        You are responsible for knowing and following the laws that apply to you, including tax rules. We screen wallet addresses against public
        sanctions lists, and we may refuse or block access where we believe the law requires it.
      </p>
    </section>

    <section id="wallet">
      <h2>4. Your Wallet and Shield</h2>
      <p>
        You can connect a Solana wallet you already use, or sign in with Google or email. Google and email sign-in create a Solana wallet for you
        through <strong>Magic</strong>, an independent wallet provider.
      </p>
      <p>
        Your Shield key is created in your browser from a signature by your wallet together with a PIN you choose. Neither the key nor the PIN is
        sent to us. That has consequences you should understand:
      </p>
      <ul>
        <li>We cannot see, reset or recover your PIN, your Shield key or your wallet.</li>
        <li>If you lose access to your wallet and your PIN, the funds in your Shield may be lost for good.</li>
        <li>Anyone who gets your wallet and your PIN can control your Shield.</li>
      </ul>
      <p>Keep your wallet, recovery phrase and PIN safe. You are responsible for everything signed with them.</p>
    </section>

    <section id="trading">
      <h2>5. Trading on Janus</h2>
      <p>
        Before you confirm an order, Janus shows you the market, price, size and the costs we know about. When you confirm, your Shield signs a
        transaction that is sent to the Solana network and to the venue. Once a transaction is confirmed on Solana, it cannot be reversed by us.
      </p>
      <ul>
        <li>Prices move. The price you get can differ from the price you saw, within the limits shown on the order.</li>
        <li>
          Prediction markets settle according to the venue's own rules and resolution sources. We don't decide outcomes and can't change them.
        </li>
        <li>
          Perps use leverage. If the price moves far enough against you, the venue will close (liquidate) your position and you lose the margin in
          it.
        </li>
        <li>Venues can pause markets, change limits, or stop operating. Janus can't override their decisions.</li>
      </ul>
      <p>Nothing on Janus is investment, financial, legal or tax advice. Prices, charts, rankings and comments are information, not recommendations.</p>
    </section>

    <section id="risks">
      <h2>6. Risks</h2>
      <p>Trading on Janus is risky and you can lose all the money you put in. In particular:</p>
      <ul>
        <li><strong>Market risk:</strong> prices of crypto assets, stocks, commodities and event outcomes can move sharply and quickly.</li>
        <li><strong>Leverage risk:</strong> leverage multiplies losses as well as gains.</li>
        <li>
          <strong>Smart-contract and network risk:</strong> the Solana network, the venues, the Privacy Cash pool and wallets are software and
          can fail, be attacked, or be congested.
        </li>
        <li>
          <strong>Privacy limits:</strong> Janus is built to make trades hard to link to your wallet, but no privacy tool is perfect. Your own
          behaviour, such as moving funds straight back to your main wallet in the same amounts, can make links easier to find.
        </li>
        <li><strong>Regulatory risk:</strong> laws about these products are changing, and access to them may be restricted in the future.</li>
      </ul>
      <p>Only trade with money you can afford to lose.</p>
    </section>

    <section id="fees">
      <h2>7. Fees</h2>
      <p>Trading through Janus can involve these costs. The order slip shows the ones that apply before you confirm:</p>
      <table>
        <thead>
          <tr><th>Cost</th><th>Charged by</th></tr>
        </thead>
        <tbody>
          <tr><td>Trading fees, for example on Phoenix 0.035% when your order takes liquidity and 0.005% when it adds liquidity</td><td>The venue</td></tr>
          <tr><td>A small one-time SOL deposit to open your account on a venue</td><td>The venue / Solana</td></tr>
          <tr><td>Withdrawal fee from the privacy pool (currently 0.35%)</td><td>Privacy Cash</td></tr>
          <tr><td>Solana network fees</td><td>The Solana network</td></tr>
          <tr><td>A Janus fee, where one applies</td><td>Janus</td></tr>
        </tbody>
      </table>
      <p>Fees set by third parties can change without notice from us. We will show any Janus fee before you trade and won't add one silently.</p>
    </section>

    <section id="conduct">
      <h2>8. Acceptable Use</h2>
      <p>You agree not to use Janus to:</p>
      <ul>
        <li>launder money, finance terrorism, evade sanctions, or hide the proceeds of crime;</li>
        <li>manipulate markets, trade on illegally obtained non-public information, or interfere with how a market resolves;</li>
        <li>attack, overload, scrape at scale, or try to break the security of Janus or the services it connects to;</li>
        <li>break the law, or the rules of the venues that fill your orders.</li>
      </ul>
      <p>
        Privacy on Janus is meant to protect ordinary people from being watched, copied or targeted. It is not a tool for breaking the law, and we
        will cooperate with lawful requests where we are required to.
      </p>
    </section>

    <section id="comments">
      <h2>9. Comments</h2>
      <p>
        Market comments are public and appear under a pseudonym, not your wallet. You're responsible for what you post. Don't post anything
        illegal, abusive, misleading or that reveals someone's personal information. We may remove comments or limit posting at our discretion.
        By posting, you let us display your comment on Janus.
      </p>
    </section>

    <section id="third-parties">
      <h2>10. Third-Party Services</h2>
      <p>
        Janus relies on services we don't control, including the Solana network, World, Jupiter, Phoenix, Privacy Cash, Magic, wallet providers
        and data providers. Their own terms and policies apply when you use them through Janus. We are not responsible for their availability,
        accuracy, decisions or losses they cause.
      </p>
    </section>

    <section id="early">
      <h2>11. Early Software</h2>
      <p>
        Janus is new and under active development. Features may change, break or be removed, and some may be marked as experimental. Please start
        with small amounts.
      </p>
    </section>

    <section id="disclaimers">
      <h2>12. Disclaimers</h2>
      <p>
        Janus is provided "as is" and "as available". To the extent the law allows, we make no warranties of any kind, express or implied,
        including that Janus will be uninterrupted, error-free, secure, or that data shown (prices, odds, balances, statistics) is accurate or
        current.
      </p>
    </section>

    <section id="liability">
      <h2>13. Limits of Liability</h2>
      <p>
        To the extent the law allows, Janus and the people who build it are not liable for any indirect, incidental, special or consequential
        losses, or for lost profits, lost funds or lost data, arising from your use of Janus, from the venues or other third-party services, from
        blockchain or smart-contract failures, or from losing access to your wallet, PIN or Shield. Where liability can't be excluded, it is
        limited to the fees you paid directly to Janus in the 12 months before the claim.
      </p>
      <p>
        You agree to cover any claims, losses or costs that arise from your breach of these Terms or your misuse of Janus. Nothing in these Terms
        limits rights you have under law that cannot be waived.
      </p>
    </section>

    <section id="changes">
      <h2>14. Changes and Ending Access</h2>
      <p>
        We may update these Terms. When we do, we'll change the date at the top, and for significant changes we'll show a notice in the app.
        Using Janus after a change means you accept the new Terms.
      </p>
      <p>
        You can stop using Janus at any time. We may suspend or end access to Janus, or to parts of it, if we need to for legal or security
        reasons or if you break these Terms. Because Janus is non-custodial, ending access to the interface never takes away your funds: they stay
        in your wallet, your Shield and on the venues, where you can reach them with any compatible tool.
      </p>
    </section>

    <section id="contact">
      <h2>15. Contact</h2>
      <p>Questions about these Terms? Contact us through {{ contactText() }}.</p>
    </section>
  </LegalDoc>
</template>
