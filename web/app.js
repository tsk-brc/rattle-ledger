'use strict';

const yen = new Intl.NumberFormat('ja-JP', { style: 'currency', currency: 'JPY' });
const KINDS = [
  ['asset', '資産'],
  ['liability', '負債'],
  ['equity', '純資産'],
  ['income', '収益'],
  ['expense', '費用'],
];
const MODES = {
  expense: {
    debit: ['expense'],
    credit: ['asset', 'liability'],
    debitLabel: '費用の科目',
    creditLabel: '支払元',
  },
  income: { debit: ['asset'], credit: ['income'], debitLabel: '入金先', creditLabel: '収入の科目' },
  transfer: {
    debit: ['asset', 'liability'],
    credit: ['asset', 'liability'],
    debitLabel: '移動先(増える側)',
    creditLabel: '移動元(減る側)',
  },
};

const state = { accounts: [], view: 'home', mode: 'expense' };

const $ = (selector) => document.querySelector(selector);

// 利用者が入力した文字列をinnerHTMLに入れないよう、要素はすべてここで組み立てる。
function h(tag, props = {}, ...children) {
  const element = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (key === 'class') element.className = value;
    else if (key.startsWith('on')) element.addEventListener(key.slice(2), value);
    else if (key in element) element[key] = value;
    else element.setAttribute(key, value);
  }
  for (const child of children.flat()) {
    if (child === null || child === undefined || child === false) continue;
    element.append(child instanceof Node ? child : String(child));
  }
  return element;
}

async function api(path, options = {}) {
  const init = { ...options };
  if (options.body !== undefined) {
    init.method = options.method || 'POST';
    init.headers = { 'Content-Type': 'application/json' };
    init.body = JSON.stringify(options.body);
  }
  const response = await fetch(path, init);
  const text = await response.text();
  let data;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = null;
  }
  if (!response.ok) throw new Error((data && data.error) || text || `HTTP ${response.status}`);
  return data;
}

let noticeTimer = null;
function notify(message, isError = false) {
  const box = $('#notice');
  box.textContent = message;
  box.classList.toggle('error', isError);
  box.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(
    () => {
      box.hidden = true;
    },
    isError ? 6000 : 3000,
  );
}

function today() {
  const now = new Date();
  const pad = (n) => String(n).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}

function accountsOf(kinds) {
  return state.accounts.filter((account) => kinds.includes(account.kind));
}

function fillAccountSelect(select, accounts, placeholder) {
  const previous = select.value;
  select.replaceChildren(
    placeholder ? h('option', { value: '' }, placeholder) : null,
    ...KINDS.map(([kind, label]) => {
      const group = accounts.filter((account) => account.kind === kind);
      if (group.length === 0) return null;
      return h(
        'optgroup',
        { label },
        group.map((account) => h('option', { value: String(account.id) }, account.name)),
      );
    }),
  );
  if ([...select.options].some((option) => option.value === previous)) select.value = previous;
}

function fillMonthSelect(select, months, allLabel) {
  const previous = select.value;
  const list = months.includes(today().slice(0, 7)) ? months : [today().slice(0, 7), ...months];
  select.replaceChildren(
    allLabel ? h('option', { value: '' }, allLabel) : null,
    ...list.map((month) => h('option', { value: month }, month.replace('-', '年') + '月')),
  );
  if ([...select.options].some((option) => option.value === previous)) select.value = previous;
}

async function loadAccounts() {
  state.accounts = await api('/api/accounts');
}

async function renderHome() {
  const select = $('#home-month');
  const month = select.value;
  const summary = await api('/api/summary' + (month ? `?month=${encodeURIComponent(month)}` : ''));
  fillMonthSelect(select, summary.months);
  select.value = summary.month || today().slice(0, 7);

  $('#home-income').textContent = yen.format(summary.income);
  $('#home-expense').textContent = yen.format(summary.expense);
  const net = $('#home-net');
  net.textContent = yen.format(summary.net);
  net.className = 'value ' + (summary.net >= 0 ? 'income' : 'expense');
  $('#home-worth').textContent = yen.format(summary.net_worth);

  const expenses = [...summary.expenses].sort((a, b) => b.amount - a.amount);
  const largest = Math.max(1, ...expenses.map((row) => row.amount));
  $('#home-expenses').replaceChildren(
    ...(expenses.length === 0
      ? [h('p', { class: 'empty' }, 'この月の支出はありません。')]
      : expenses.map((row) => {
          const fill = h('div', { class: 'bar-fill' });
          fill.style.width = `${Math.max(2, (row.amount / largest) * 100)}%`;
          return h(
            'div',
            { class: 'bar-row' },
            h('span', {}, row.name),
            h('div', { class: 'bar-track' }, fill),
            h('span', { class: 'num' }, yen.format(row.amount)),
          );
        })),
  );

  $('#home-accounts').replaceChildren(
    ...summary.accounts.map((account) =>
      h(
        'tr',
        {},
        h('td', {}, account.name, h('span', { class: 'tag' }, account.kind_label)),
        h('td', { class: 'num' }, yen.format(account.balance)),
      ),
    ),
  );
}

function setMode(mode) {
  state.mode = mode;
  for (const button of document.querySelectorAll('.segmented button')) {
    button.setAttribute('aria-pressed', String(button.dataset.mode === mode));
  }
  const compound = mode === 'compound';
  $('#simple-form').hidden = compound;
  $('#compound-form').hidden = !compound;
  if (compound) {
    if ($('#compound-lines').children.length === 0) {
      addLine();
      addLine();
    }
    refreshLineSelects();
    updateCompound();
  } else {
    const config = MODES[mode];
    const form = $('#simple-form');
    $('#simple-debit-label').textContent = config.debitLabel;
    $('#simple-credit-label').textContent = config.creditLabel;
    fillAccountSelect(form.debit, accountsOf(config.debit), '選んでください');
    fillAccountSelect(form.credit, accountsOf(config.credit), '選んでください');
    updateSimplePreview();
  }
}

function nameOf(id) {
  const account = state.accounts.find((item) => String(item.id) === String(id));
  return account ? account.name : '?';
}

function updateSimplePreview() {
  const form = $('#simple-form');
  const amount = Number(form.amount.value);
  const preview = $('#simple-preview');
  if (!form.debit.value || !form.credit.value || !(amount > 0)) {
    preview.textContent = '';
    return;
  }
  if (form.debit.value === form.credit.value) {
    preview.textContent = '同じ科目どうしでは記録できません。';
    preview.className = 'preview bad';
    return;
  }
  preview.className = 'preview';
  preview.textContent = `仕訳: (借方) ${nameOf(form.debit.value)} ${yen.format(amount)} / (貸方) ${nameOf(form.credit.value)} ${yen.format(amount)}`;
}

async function submitSimple(event) {
  event.preventDefault();
  const form = event.target;
  const amount = Number(form.amount.value);
  if (form.debit.value === form.credit.value) {
    notify('同じ科目どうしでは記録できません。', true);
    return;
  }
  try {
    await api('/api/entries', {
      body: {
        date: form.date.value,
        memo: form.memo.value,
        lines: [
          { account: Number(form.debit.value), debit: amount, credit: 0 },
          { account: Number(form.credit.value), debit: 0, credit: amount },
        ],
      },
    });
    notify('記録しました。');
    form.amount.value = '';
    form.memo.value = '';
    updateSimplePreview();
    await loadAccounts();
  } catch (error) {
    notify(error.message, true);
  }
}

function addLine() {
  const select = h('select', { class: 'line-account', onchange: updateCompound });
  fillAccountSelect(select, state.accounts, '科目');
  const debit = h('input', {
    type: 'number',
    min: '0',
    step: '1',
    inputMode: 'numeric',
    class: 'line-debit',
    oninput: updateCompound,
  });
  const credit = h('input', {
    type: 'number',
    min: '0',
    step: '1',
    inputMode: 'numeric',
    class: 'line-credit',
    oninput: updateCompound,
  });
  const row = h(
    'tr',
    {},
    h('td', {}, select),
    h('td', {}, debit),
    h('td', {}, credit),
    h(
      'td',
      {},
      h(
        'button',
        {
          type: 'button',
          class: 'icon',
          title: 'この行を消す',
          'aria-label': 'この行を消す',
          onclick: () => {
            row.remove();
            updateCompound();
          },
        },
        '×',
      ),
    ),
  );
  $('#compound-lines').append(row);
  updateCompound();
}

function refreshLineSelects() {
  for (const select of document.querySelectorAll('.line-account'))
    fillAccountSelect(select, state.accounts, '科目');
}

function compoundLines() {
  return [...$('#compound-lines').children].map((row) => ({
    account: Number(row.querySelector('.line-account').value),
    debit: Number(row.querySelector('.line-debit').value || 0),
    credit: Number(row.querySelector('.line-credit').value || 0),
  }));
}

function updateCompound() {
  const lines = compoundLines();
  const debit = lines.reduce((sum, line) => sum + line.debit, 0);
  const credit = lines.reduce((sum, line) => sum + line.credit, 0);
  $('#compound-debit').textContent = yen.format(debit);
  $('#compound-credit').textContent = yen.format(credit);
  const status = $('#compound-status');
  const submit = $('#compound-form button[type=submit]');
  // ここでの確認は入力の手助けだけで、借方と貸方の一致はサーバーが必ず確かめる。
  if (debit === 0 && credit === 0) {
    status.textContent = '借方と貸方の合計が一致すると記録できます。';
    status.className = 'preview';
  } else if (debit === credit) {
    status.textContent = '借方と貸方が一致しています。';
    status.className = 'preview good';
  } else {
    status.textContent = `差額 ${yen.format(Math.abs(debit - credit))}(${debit > credit ? '貸方' : '借方'}が不足)`;
    status.className = 'preview bad';
  }
  submit.disabled = !(debit > 0 && debit === credit);
}

async function submitCompound(event) {
  event.preventDefault();
  const form = event.target;
  const lines = compoundLines().filter((line) => line.account || line.debit || line.credit);
  try {
    await api('/api/entries', { body: { date: form.date.value, memo: form.memo.value, lines } });
    notify('記録しました。');
    form.memo.value = '';
    $('#compound-lines').replaceChildren();
    addLine();
    addLine();
    await loadAccounts();
  } catch (error) {
    notify(error.message, true);
  }
}

async function renderJournal() {
  const months = (await api('/api/summary')).months;
  fillMonthSelect($('#journal-month'), months, 'すべての月');
  fillAccountSelect($('#journal-account'), state.accounts, 'すべての科目');

  const query = new URLSearchParams();
  if ($('#journal-month').value) query.set('month', $('#journal-month').value);
  if ($('#journal-account').value) query.set('account', $('#journal-account').value);
  const entries = await api('/api/entries?' + query);

  const side = (entry, key) =>
    entry.lines
      .filter((line) => line[key] > 0)
      .map((line) => h('span', { class: 'sub' }, `${line.account_name} ${yen.format(line[key])}`));

  $('#journal-rows').replaceChildren(
    ...entries.map((entry) => {
      const reversed = entry.reversed_by !== null;
      let action = null;
      if (!reversed && entry.reverses === null) {
        action = h('button', { type: 'button', class: 'danger' }, '取消');
        action.addEventListener('click', () => reverseEntry(entry, action));
      }
      return h(
        'tr',
        { class: reversed ? 'reversed' : '' },
        h('td', {}, entry.date),
        h(
          'td',
          {},
          h('span', { class: 'memo' }, entry.memo || '(摘要なし)'),
          reversed ? h('span', { class: 'tag' }, `#${entry.reversed_by}で取消済`) : null,
          entry.reverses !== null ? h('span', { class: 'tag' }, '逆仕訳') : null,
        ),
        h('td', {}, side(entry, 'debit')),
        h('td', {}, side(entry, 'credit')),
        h('td', { class: 'num' }, yen.format(entry.total)),
        h('td', {}, action),
      );
    }),
  );
  $('#journal-empty').hidden = entries.length > 0;
}

async function reverseEntry(entry, button) {
  if (!button.classList.contains('confirm')) {
    button.classList.add('confirm');
    button.textContent = 'もう一度押すと取消';
    setTimeout(() => {
      button.classList.remove('confirm');
      button.textContent = '取消';
    }, 4000);
    return;
  }
  try {
    await api(`/api/entries/${entry.id}/reverse`, { body: { date: today() } });
    notify(`仕訳#${entry.id}を逆仕訳で取り消しました。`);
    await loadAccounts();
    await renderJournal();
  } catch (error) {
    notify(error.message, true);
  }
}

async function renderTrial() {
  const trial = await api('/api/trial-balance');
  $('#trial-rows').replaceChildren(
    ...trial.rows
      .filter((row) => row.debit > 0 || row.credit > 0)
      .map((row) =>
        h(
          'tr',
          {},
          h('td', {}, row.kind_label),
          h('td', {}, row.name),
          h('td', { class: 'num' }, yen.format(row.debit)),
          h('td', { class: 'num' }, yen.format(row.credit)),
          h('td', { class: 'num' }, yen.format(row.balance)),
        ),
      ),
  );
  $('#trial-debit').textContent = yen.format(trial.debit);
  $('#trial-credit').textContent = yen.format(trial.credit);
  const status = $('#trial-status');
  status.textContent = trial.balanced ? '借方と貸方の合計が一致' : '合計が一致しません';
  status.className = 'badge' + (trial.balanced ? '' : ' bad');
}

async function renderAccounts() {
  await loadAccounts();
  $('#account-groups').replaceChildren(
    ...KINDS.map(([kind, label]) => {
      const group = accountsOf([kind]);
      if (group.length === 0) return null;
      return h(
        'div',
        {},
        h('p', { class: 'group-title' }, label),
        h(
          'table',
          { class: 'table compact' },
          h(
            'tbody',
            {},
            group.map((account) =>
              h('tr', {}, h('td', {}, account.name), h('td', { class: 'num' }, yen.format(account.balance))),
            ),
          ),
        ),
      );
    }),
  );
}

async function submitAccount(event) {
  event.preventDefault();
  const form = event.target;
  try {
    const account = await api('/api/accounts', { body: { name: form.name.value, kind: form.kind.value } });
    notify(`「${account.name}」を追加しました。`);
    form.name.value = '';
    await renderAccounts();
  } catch (error) {
    notify(error.message, true);
  }
}

const RENDER = {
  home: renderHome,
  input: async () => setMode(state.mode),
  journal: renderJournal,
  trial: renderTrial,
  accounts: renderAccounts,
};

async function show(view) {
  state.view = view;
  for (const button of document.querySelectorAll('.tabs button')) {
    button.setAttribute('aria-selected', String(button.dataset.view === view));
  }
  for (const section of document.querySelectorAll('.view')) {
    section.hidden = section.id !== `view-${view}`;
  }
  try {
    await RENDER[view]();
  } catch (error) {
    notify(error.message, true);
  }
}

async function start() {
  for (const button of document.querySelectorAll('.tabs button')) {
    button.addEventListener('click', () => show(button.dataset.view));
  }
  for (const button of document.querySelectorAll('.segmented button')) {
    button.addEventListener('click', () => setMode(button.dataset.mode));
  }
  for (const input of document.querySelectorAll('input[type=date]')) input.value = today();

  const simple = $('#simple-form');
  simple.addEventListener('submit', submitSimple);
  simple.addEventListener('input', updateSimplePreview);
  $('#compound-form').addEventListener('submit', submitCompound);
  $('#add-line').addEventListener('click', addLine);
  $('#account-form').addEventListener('submit', submitAccount);
  $('#home-month').addEventListener('change', renderHome);
  $('#journal-month').addEventListener('change', renderJournal);
  $('#journal-account').addEventListener('change', renderJournal);

  try {
    await loadAccounts();
  } catch (error) {
    notify(`サーバーに接続できません: ${error.message}`, true);
  }
  await show('home');
}

start();
