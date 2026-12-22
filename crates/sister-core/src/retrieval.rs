//! 產品與 replay harness 共用的檢索接線。
//!
//! `Db::search` 是文字索引（FTS trigram/unicode61/bigram，必要時 LIKE fallback）；
//! [`crate::answer::answers`] 是 L1 facts。這裡用型別選擇要不要接上後者，讓 CLI、
//! 字母人與評測不必各手抄一次「時間題不能跑 facts」那組分支。

use anyhow::{Result, ensure};

use crate::activity::Activity;
use crate::answer::{Answer, Answers, answers_during};
use crate::db::{Db, IndexedCandidate, Kept};
use crate::model::{Millis, SearchHit};
use crate::question::{self, Shape};

/// 呼叫端保留原因與實際比對字，不得由原問句重算。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", content = "terms", rename_all = "snake_case")]
pub enum SearchAdjustment {
    Glued(String),
    Relaxed(String),
    /// 放寬過、他問的是「什麼時候」（`crate::facts::WHEN_ASKS`，或尾巴的「時間」，
    /// 見 `TAIL_ASKS`），而且放寬之後底下有東西。改找的字裡已經沒有那幾個字了，
    /// 底下的時間只剩她記下每一筆的時刻，所以要講明。放寬之後還是空手的話用
    /// [`Self::Relaxed`]。
    RelaxedWhen(String),
}

impl SearchAdjustment {
    pub fn message(&self) -> String {
        match self {
            Self::Glued(x) => format!(
                "我拿去比對的是「{x}」——那是從你打的字黏出來的，不是一個詞。直接打你要的那個詞再問一次。"
            ),
            Self::Relaxed(x) => format!("我對不到你打的那一串，所以改用「{x}」去找。"),
            Self::RelaxedWhen(x) => format!(
                "我對不到你打的那一串，所以改用「{x}」去找。底下每一筆的時間，是我記下那一筆的時候。"
            ),
        }
    }
}

/// 第一次查詢整段都空了之後，能不能改拿較短的一段再查一次。
///
/// 第一次拿去比對的字一個都不改。這裡只決定第二次。
///
/// alpha.157 第一輪只問索引：頭尾連續沒看過的條件可以拿掉，看過的就停。
/// 帳單夾具裡「怎麼」「哪裡」「請問」從來沒出現，所以那一輪是綠的。把 repo
/// 的中文文件（約 24 萬字，主題字都排除）當背景，灌進同一套演算法之後，
/// 這些字一定看過，放寬就停在它們前面：
///
/// - `ERR_DEPLOY_42 怎麼回事`：沒有背景改用「ERR_DEPLOY_42」並找到；有背景改用
///   「ERR_DEPLOY_42 怎麼」，0 筆。
/// - `部署失敗怎麼辦`／`部署失敗是什麼原因`：沒有背景找到；有背景空手。
/// - `客服電話怎麼打`：沒有背景找到號碼；有背景改用「客服電話怎麼」，空手。
/// - `月報連結在哪裡`／`告訴我 月報連結`／`電信帳單寄到哪`：沒有背景找到；有背景空手。
/// - `幫我看一下客服專線`：沒有背景找到；有背景空手。
///
/// 主題也有同一個洞：`退款電話怎麼打` 的主題被算成「退款 怎麼打」，「怎麼」看過，
/// 保護放行，改去找「電話怎麼打」。
///
/// 第二輪在問索引之前先走一張封閉的問句詞清單 [`QUESTION_WORDS`]，不靠那些字
/// 剛好沒看過。問句詞是這一張；口語開頭是旁邊另一張 [`SPOKEN_LEAD_INS`]，
/// 各只有一份，不複製到 facts 或索引。問句詞中文整段比對；英文是獨立 token、
/// 不分大小寫，邊界與類型詞同一支 [`crate::facts::kind_word_match_end`]（`show`
/// 裡的 how 不算）。口語開頭的英文另有更嚴的邊界，見 [`ascii_lead_in_end`]。落在類型詞裡面的不算：「多少錢」「繳多少」
/// 「付多少」「欠多少」是答案種類，不是問句。問時間的那幾個是例外，見下一段。
/// 前面已經有內容，就只留前面，後面連類型詞一起丟、不接回去。前面只有空白或虛字，
/// 就只拿掉這個詞再往後看，
/// 所以「為什麼部署失敗」留下「部署失敗」，「怎麼找客服電話」留下「找客服電話」，
/// 再交給索引把「找」拿掉。
///
/// 問時間的說法（[`crate::facts::WHEN_ASKS`]：「什麼時候」「幾點」「何時」、when）
/// 自己也是類型詞，alpha.161 起照樣在這裡切。alpha.157 到 alpha.160 不切，理由是
/// 「什麼時候」是他要的日期，畫面上沒有日期就該空手，`common_words_relax.rs` 有一條
/// 測試釘著這一句。推翻它的理由：錄影機對「什麼時候」本來就有一個答案，就是她記下
/// 它的那一刻。對「多少錢」沒有，截圖的時間不是金額，所以錢那幾個照舊不切。第一次
/// 查詢照樣去找寫在主題旁邊的日期時間，這裡只管那一趟整段空手之後。
///
/// 代價：問的是還沒到的事（「預算表什麼時候交」，而畫面上沒寫日期），找到的是她看到
/// 「預算表」那幾張畫面的時間，不是要交的那一天。所以這種放寬另用
/// [`SearchAdjustment::RelaxedWhen`]，多講一句「底下每一筆的時間，是我記下那一筆的
/// 時候」，不沿用籠統的那一句。`when_questions.rs` 釘著這個代價。
///
/// 同一種問法換成名詞放在尾巴（「部署失敗的時間」「部署失敗的原因」），alpha.163
/// 起剝完問句詞再剝，見 [`TAIL_ASKS`]。「時間」照上一段講明底下的時間是記下的時候。
///
/// 刻意不收：單獨的「幾」（「幾號」分不出日期和號碼，還有「幾乎」；「幾點」在
/// [`crate::facts::WHEN_ASKS`]）、嗎／呢／吧（[`question::terms`] 已經剝頭尾虛字）。
///
/// 問句頭尾另外套 [`crate::facts::strip_fact_question_edges`]，和 facts 主題
/// 同一張表。那張表多的是「幫我看一下」「幫我看」「查一下」「找一下」「看一下」。
/// 口語開頭不進那張表。切完再跑一次 [`question::terms`]，把「敗是」「案在」這種
/// 交界虛字剝掉。交界雙字在用過的索引裡常常看過，只靠尾端零命中拿不掉。
///
/// 主題保護改看這段剝完的字，不看原問句：原問句有類型詞，而且剝完之後的主題
/// 在索引裡一個條件都沒看過，就不放寬。「不用改」和「太長沒檢查」仍然不是
/// 「沒看過」。剝完是空的，或最後的候選字和原本的 terms 相同，也不放寬。
///
/// 代價（`relax_peel_pays_the_measured_cost` 量的，帳單那一張畫面）：
///
/// - 問句詞後面的類型詞會一起丟掉。「客服怎麼打電話」改用「客服」。facts 答案
///   0 筆，因為候選裡已經沒有「電話」；原文 1 筆，就是「客服專線 0800-000-123」。
/// - 沒有具體主題時，剩下的普通字會被拿去找，但是兩種走法不一樣。「這個東西是什麼」
///   的「這個」「是什麼」本來就是虛字，第一次查詢就拿「東西」去找：畫面上沒有，
///   就是 0 筆、不說改用了什麼，也不再縮。畫面上有「這個東西在桌上」時，第一次
///   就命中，同樣不放寬。「這個東西怎麼用」的「怎麼」不是虛字，第一次「東西怎麼用」
///   對不到，放寬才改用「東西」，那一筆就找到了。
///
/// 第三輪用同一份 repo 中文文件（約 24 萬字，主題字都排除）當背景，量問句詞
/// 前面的口語。那些字在用過的索引裡一定看過，第二輪又規定前面有內容就留下：
///
/// - `所以為什麼部署失敗` 改用「所以」，5 張不相干的畫面。沒有背景時索引沒看過
///   「所以」，整段 [`IndexedCandidate::NoneSeen`]，連「部署失敗」都不再找。
///   `我想問為什麼部署失敗` 一樣：有背景改用「想問」，沒有背景空手。
/// - `可是怎麼辦` 改用「可是」，4 張。
/// - `怎麼回事`／`這是怎麼回事` 改用「回」。[`question::terms`] 的理由是：一個字的
///   查詢不是查詢，是掃描。
/// - `電話怎麼打` 改用「電話」，任意一支號碼。`應繳金額怎麼算` 改用「應繳金額」，
///   5 筆不相干的金額。`哪個網址` 改用「網址」，5 個任意網址。alpha.155 已經出貨
///   的話是：整句話裡她看過的字只剩「多少錢」這種類型詞，那時候她寧可說不知道，
///   也不會拿另一個數字來湊。
/// - `哪裡有客服電話` 只切掉「哪」，改用「裡有客服電話」，0 筆。
///
/// 口語開頭因此另做一張封閉清單，而且只給這一次放寬用。封閉是因為只收這份背景
/// 裡量到、又會被第二輪留在前面的那些說法；「找」「查」「打」這種索引分得出來的
/// 字不寫進來。只給放寬用，是因為 [`crate::facts::strip_fact_question_edges`]
/// 那張表 facts 主題也在用，加進去第一次查詢的答案就變了。
/// 「哪裡」前後緊接的問法是例外，alpha.165 起一起切掉（[`widen_where`]）：「找得到」
/// 「可以找到」在那份背景裡看過，索引分不出來，alpha.164 的「哪裡找得到月報連結」
/// 因此改用「找得到月報連結」、空手。「怎麼找月報連結」的「找」照舊交給索引。
/// alpha.166 起，說自己怎麼找的「找不到」「有沒有看到」「想找」也是例外
/// （[`strip_looking`]）：alpha.165 的「為什麼找不到月報連結」改用「找不到月報連結」、
/// 空手。
/// 「到底」「那麼」的第一個字是虛字。先跑 [`question::terms`] 再認開頭，整段
/// 已經不在了，所以每一圈先看原樣開頭；不是口語開頭才跑 terms、剝問句頭尾，
/// 再認一次。「所以我想問為什麼部署失敗」先拿掉「所以」，terms 剝掉「我」，
/// 再拿掉「想問」。
///
/// 「哪」單獨一個字會切在詞中間，所以「哪個」「哪一個」整段收進
/// [`QUESTION_WORDS`]，「哪裡」「哪兒」整段收進 [`WHERE_WORDS`]。同一位置本來就
/// 取最長。「哪裡有客服電話」拿掉「哪裡」，最後一次 [`question::terms`] 再剝掉「有」。
///
/// 最後的候選字，不論索引改過（[`IndexedCandidate::Changed`]）還是原樣留著
/// （[`IndexedCandidate::Unchanged`]），都再過兩道出口，過不了就不放寬：
///
/// - 去掉空白後不到兩個字。一個字的查詢不是查詢，是掃描。
/// - 有類型詞、而且沒有主題：[`crate::facts::kinds_for_query`] 非空，並且
///   [`crate::facts::topic_constraint`] 是 `None`。只剩類型詞就寧可說不知道。
///
/// 第三輪自己量到的代價（背景探針：bg=0 是基準語料加「月報連結已更新」，沒有
/// 那 24 萬字；bg=1 再灌進 repo 中文文件）：
///
/// - `應繳金額怎麼算`：沒有那 24 萬字時，上一輪改用「應繳金額」答得出 NT$1,350。
///   這一輪 bg=0 和 bg=1 都是 `searched=None`、answers 空、hits 0。候選字只剩
///   類型詞，不放寬，所以不答那筆 NT$1,350，也不拿背景裡別的金額來湊。
/// - `到底部設定在哪`：「到底」正好是「到底部」的開頭，整段被拿掉。bg=0 剩下的
///   「部設定」沒看過，不放寬；畫面上的 terms 仍是「底部設定在哪」（「到」本來
///   就是虛字），answers 空、hits 0。bg=1 索引把「部」拿掉，改用「設定」，
///   answers 空、hits 5，是不相干的原文。
/// - `誰改了月報連結`：bg=1 改用「改了月報連結」，answers 空、hits 0。
///   「誰」拿掉之後「改了」在那 24 萬字裡看過，整段留著，對不到「月報連結已更新」。
///   bg=0「改了」沒看過，會縮成「月報連結」並命中那一筆，answers 仍是空的。
///   這一支到現在還是這樣；alpha.162 起由下一步 [`joint_retry`] 在「了」切開接住。
///
/// 英文接頭（[`ENGLISH_JOINTS`]）前面那一段整段沒看過，這一步就不出候選字。
/// 「invoice for alpha」問的是 invoice，for 後面那段只是在說哪一張；invoice 沒看過，
/// 索引會把它當成沒看過的頭拿掉，改用「for alpha」或「alpha」去找，拿寫著 alpha
/// 的畫面來湊。alpha.164 起「where is the invoice for alpha」剝完也是這一串，
/// 所以這裡一起擋。下一步 [`joint_retry`] 照樣會試，每一段都是條件，invoice
/// 沒看過就空手。
///
/// 候選字從「的」開始，也不放寬：前面的主題沒看過、被索引拿掉，剩下的「的⋯」只是
/// 在說哪一種。文件背景裡「火星」沒看過、「的畫面」看過，alpha.165 把「火星的畫面」
/// 改用「的畫面」，拿 5 張不相干的畫面來湊；alpha.166 起「找不到火星的畫面」剝完也是
/// 這一串。「的」前面沒看過、「的」也一起被拿掉的，照舊改用後面那段：「公司的月報連結」
/// 問的是月報連結，「公司」沒看過照樣找。不能反過來要求「的」前面看過：那一段常常只是
/// 修飾，這樣擋，「公司的客服專線」「客戶的月報連結」都會空手。
///
/// 反過來，最後一個「的」「了」後面那段整段被拿掉的，也不放寬（[`drops_the_last_piece`]）。
/// 那一段才是他問的東西，前面只是在說是誰的、做了什麼：文件背景裡「火星」沒看過、「公司」
/// 看過，alpha.167 把「公司的火星」改用「公司」，拿 2 筆不相干的字來湊。
fn retry_candidate(db: &Db, query: &str, peeled: &str) -> Result<Option<String>> {
    let original = question::terms(query);
    if let Some(head) = before_english_joint(peeled)
        && db.indexed_candidate(head)? == IndexedCandidate::NoneSeen
    {
        return Ok(None);
    }
    let (candidate, end) = match db.indexed_candidate(peeled)? {
        IndexedCandidate::Changed(Kept { text, end }) => (text, end),
        IndexedCandidate::Unchanged => (peeled.to_string(), peeled.len()),
        IndexedCandidate::NoneSeen | IndexedCandidate::TooLong => return Ok(None),
    };
    if candidate.is_empty() || candidate == original || candidate.starts_with('的') {
        return Ok(None);
    }
    if drops_the_last_piece(peeled, end) {
        return Ok(None);
    }
    // `Changed` 和 `Unchanged` 都已經折成 `candidate`，兩道出口只寫一次。
    // 切段那一步（`joint_retry`）也過同一支 `candidate_refused`。
    if candidate_refused(&candidate) {
        return Ok(None);
    }
    Ok(Some(candidate))
}

/// 最後一個接頭（[`joints`]）後面那段剝掉虛字還有兩個字以上，`text[..end]` 卻留不到
/// 其中兩個字：他問的東西整段被拿掉了。「公司的火星」留下「公司」或「公司的」，「誰改了
/// 火星」留下「改了」。一個字的段不算，和 [`joint_retry`] 丟掉一個字的段同一個理由：
/// 「部署失敗的話」的「話」本來就不是條件。
fn drops_the_last_piece(text: &str, end: usize) -> bool {
    let Some(&(at, joint)) = joints(text).last() else {
        return false;
    };
    let after = at + joint.len_utf8();
    let asked = |piece: &str| {
        let piece = question::terms(piece);
        !question::only_filler(piece) && piece.chars().count() >= 2
    };
    asked(&text[after..]) && !asked(&text[after..end.max(after)])
}

/// 第一個英文接頭前面那一段：「invoice for alpha」的「invoice」。沒有接頭，或
/// 接頭就在開頭（「for the vendor」），是 `None`。接頭要是空白隔開的一整個字，
/// format 裡的 for 不算。
fn before_english_joint(text: &str) -> Option<&str> {
    let mut at = 0;
    for word in text.split_whitespace() {
        let start = at + text[at..].find(word)?;
        if ENGLISH_JOINTS.iter().any(|w| word.eq_ignore_ascii_case(w)) {
            let before = text[..start].trim_end();
            return (!before.is_empty()).then_some(before);
        }
        at = start + word.len();
    }
    None
}

/// 空手之後要依序找的候選字。
#[derive(Debug, PartialEq, Eq)]
struct RelaxPlan {
    /// [`retry_candidate`]：索引拿掉頭尾沒看過的條件。有的話先找它。
    indexed: Option<String>,
    /// [`joint_retry`]：`indexed` 沒有或空手才找。
    joint: Option<String>,
    /// 他問的是時間：問句裡有 [`crate::facts::WHEN_ASKS`]，或剝字時拿掉了尾巴的
    /// 「時間」（[`TAIL_ASKS`]）。兩種字都不會留在候選字裡。
    asks_when: AsksWhen,
}

/// 他是不是在問「什麼時候」。放寬之後找得到時，決定要不要多講「底下每一筆的
/// 時間，是我記下那一筆的時候」。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AsksWhen(bool);

/// 產品路徑和測試都從這裡拿放寬的候選字。`None` 就是這一題不放寬。
fn relax_plan(db: &Db, query: &str) -> Result<Option<RelaxPlan>> {
    let Some(peeled) = relax_base(db, query)? else {
        return Ok(None);
    };
    let indexed = retry_candidate(db, query, peeled.text)?;
    // 第一次查詢拿去比對的就是這一串（`question::terms_with_retreat` 的第一格）。
    let original = question::terms(query);
    let joint = joint_retry(peeled.text, &[Some(original), indexed.as_deref()]);
    let asks_when = AsksWhen(crate::facts::asks_when(query) || peeled.tail_when.0);
    Ok(Some(RelaxPlan {
        indexed,
        joint,
        asks_when,
    }))
}

/// 兩步放寬共用的前提：剝完的字，和類型詞保護。`None` 就是這一題不放寬，
/// [`retry_candidate`] 和 [`joint_retry`] 都不跑。
fn relax_base<'q>(db: &Db, query: &'q str) -> Result<Option<Peeled<'q>>> {
    // 「可以幫我嗎」沒有說要找什麼。第一次照原字查；若整句空手，不能只拿
    // 「可以」或「麻煩」去撈一張不相干的畫面。這裡只擋沒有找法、沒有主題的
    // 請求；「可以幫我找月報連結嗎」仍交給 strip_looking。
    if help_request_without_subject(query) {
        return Ok(None);
    }
    // 傳原句，不傳 `question::terms(query)`。「到」「那」是虛字，先跑 terms 會把
    // 「到底」「那麼」吃成「底」「麼」，口語開頭整段對不到。剝完再和它比。
    let peeled = peel_retry(query);
    if peeled.text.is_empty() {
        return Ok(None);
    }
    if !crate::facts::kinds_for_query(query).is_empty()
        && let Some(topic) = crate::facts::topic_constraint(peeled.text)
        && db.indexed_candidate(&topic)? == IndexedCandidate::NoneSeen
    {
        return Ok(None);
    }
    Ok(Some(peeled))
}

/// 請她幫忙（含「幫我找一下」）、卻沒有說要找什麼。供 CLI、desktop 在進大腦之前判斷；
/// 完整原句仍可先在本機比對，真的記過就照常給出處。
pub fn help_request_without_subject(query: &str) -> bool {
    let text = query.trim_end_matches(|c: char| {
        c.is_whitespace() || matches!(c, '嗎' | '吗' | '呢' | '吧' | '?' | '？')
    });
    // 「翻一下」在 HELP_LOOKS 裡是一個完整找法；先認原句，再把「找一下」
    // 這種語尾的「一下」拿掉。順序反過來會把「幫我翻一下」剝成不認得的「幫我翻」。
    let help_len = longest_suffix(text, HELP_ASKS)
        .max(help_look_suffix(text))
        .or_else(|| {
            let shorter = text.strip_suffix("一下")?;
            longest_suffix(shorter, HELP_ASKS)
                .max(help_look_suffix(shorter))
                .map(|len| len + "一下".len())
        });
    let Some(help_len) = help_len else {
        return false;
    };
    let mut before = text[..text.len() - help_len].trim_start();
    while let Some(len) = longest_prefix(before, LOOK_HEAD_BEFORES) {
        before = &before[len..];
    }
    question::only_filler(before)
}

/// [`joint_retry`] 切段的字。空白和中文標點另外也切。
const JOINTS: &[char] = &['的', '了'];

/// 「的」「了」是詞的一部分、不是接頭的：切開會剩一個字而被丟掉。
const JOINT_INSIDE_WORDS: &[&str] = &["目的", "了解"];

/// `text` 裡當接頭用的「的」「了」和它們的位置。[`JOINT_INSIDE_WORDS`] 裡的不算。
/// [`joint_retry`] 在這裡切段，[`drops_the_last_piece`] 看最後一個後面那段。
fn joints(text: &str) -> Vec<(usize, char)> {
    let inside: Vec<std::ops::Range<usize>> = JOINT_INSIDE_WORDS
        .iter()
        .flat_map(|word| text.match_indices(word))
        .map(|(at, word)| at..at + word.len())
        .collect();
    text.char_indices()
        .filter(|&(at, c)| JOINTS.contains(&c) && !inside.iter().any(|word| word.contains(&at)))
        .collect()
}

/// 英文的接頭：「the release candidate for alpha」的 for 和「月報的連結」的「的」一樣，
/// 畫面上不一定有。英文本來就在空白切開，這幾個字切出來那一段丟掉，不當條件。
/// on、to、up 和 the、a 已經是 [`question::terms`] 的虛字。
const ENGLISH_JOINTS: &[&str] = &["of", "for", "in", "at", "by", "with", "from", "about"];

/// [`retry_candidate`] 也空手（或根本沒有候選字）之後的最後一步。
///
/// 那一步整段照原樣對。問句裡的「的」「了」是接頭，畫面上不一定有：
/// 「誰改了月報連結」剝掉「誰」剩「改了月報連結」，畫面寫的是「月報連結已更新」；
/// 「月報的連結」對不到「月報連結」。用過一陣子的索引裡「改了」看過，那一步
/// 不會把它當成沒看過的頭拿掉。
///
/// 這一步把剝完的字在空白、中文標點和「的」「了」切開，每段再剝一次頭尾虛字，
/// 剩下的每一段都是必要條件：「月報 連結」「更新 月報連結」。
///
/// - 不到兩個字的段不要：一個字的條件不是條件，是掃描（和 [`candidate_refused`]
///   同一個理由）。「改了」的「改」只能丟掉。
/// - [`ENGLISH_JOINTS`] 那一段也不要：「the release candidate for alpha」的 for
///   和「的」一樣是接頭，找的是「release candidate alpha」。整段等於那個字才算，
///   format 裡的 for 不算。
/// - 兩個字以上的段一律留著，看過沒看過都一樣。沒看過的段和別的段不可能在同一
///   筆字裡，所以「客服 退款 專線」照舊空手；看過的段可能就是他要的那個人或那件事，
///   丟掉就是答另一題（`indexed_noise_remains_a_required_condition`）。
/// - [`JOINT_INSIDE_WORDS`] 裡的詞不切：「出差的目的地」是「出差 目的地」。
///
/// 從剝完的字切，不從上一步的候選字切。上一步會把沒看過的頭切掉一半：「會議的
/// 密碼」在沒看過「會議」的索引上是「議的密碼」，再切就剩「議」一個字被丟掉，
/// 等於整個主題不見。從候選字切的那一版在 58 萬字那份上量過：改用「密碼」，
/// 拿兩筆不相干的字來湊。
///
/// 過 [`candidate_refused`]，和第一次查詢或上一步一樣的字不再找。空手就照舊報
/// 上一步的候選字，這一步不出聲。
///
/// 探針（基準語料加「月報連結已更新」；背景三份：沒有、`common_words_relax.rs`
/// 那 17 句、repo 中文文件 58 萬字且主題字的行排除）：
///
/// - 三份都從 0 筆變成找到那一張：`誰更新了月報連結`（改用「更新 月報連結」）、
///   `月報的連結`、`月報的連結在哪`（「月報 連結」）。`誰改了月報連結`、`為了部署失敗`、
///   `部署失敗的話怎麼辦` 以前只有 58 萬字那份空手。這一輪還列著 `where is the release
///   candidate` 和 `when is the release candidate`（「is release candidate」）：is 是
///   條件，那張畫面上剛好有 is 才找得到，`when is ERR_DEPLOY_42` 空手。alpha.164 起
///   問句詞後面的 is 在剝字時就拿掉（[`strip_english_inversion`]），這三題改用
///   「release candidate」「ERR_DEPLOY_42」，上一步就找到。
/// - 還是空手：三份都空手的 `部署失敗的期限`（類型詞）、`退款的電話`、
///   `上次看到的連結`（剝完只剩類型詞，[`candidate_refused`]）。這一輪還列著 58 萬字那份上的
///   `部署失敗的原因`、`上次看到的月報連結`（「原因」「上次看到」看過，是必要條件），
///   和三份都空手的 `部署失敗的時間`（類型詞）；alpha.163 起這三題在剝字時就把
///   「原因」「上次」「時間」拿掉（[`TAIL_ASKS`]、[`SPOKEN_LEAD_INS`]），三份都找到。
///
/// 代價：`部署失敗的目的` 改用「部署失敗」。[`question::terms`] 先把句尾的「的」
/// 當虛字剝掉，剩「部署失敗的目」，「目」只剩一個字；另外兩份以前就是這樣答
/// （上一步把沒看過的尾巴拿掉）。「的」「了」在別的詞裡、又不在
/// [`JOINT_INSIDE_WORDS`] 的照切：「受不了部署失敗」去找「受不 部署失敗」。
fn joint_retry(base: &str, tried: &[Option<&str>]) -> Option<String> {
    let joints = joints(base);
    let mut pieces = Vec::new();
    let mut start = 0;
    for (at, c) in base.char_indices() {
        if joints.contains(&(at, c)) || c.is_whitespace() || question::is_cjk_punct(c) {
            pieces.push(&base[start..at]);
            start = at + c.len_utf8();
        }
    }
    pieces.push(&base[start..]);
    let candidate = pieces
        .into_iter()
        .map(question::terms)
        .filter(|piece| {
            !question::only_filler(piece)
                && piece.chars().count() >= 2
                && !ENGLISH_JOINTS.iter().any(|w| piece.eq_ignore_ascii_case(w))
        })
        .collect::<Vec<_>>()
        .join(" ");
    if candidate.is_empty()
        || tried.contains(&Some(candidate.as_str()))
        || candidate_refused(&candidate)
    {
        return None;
    }
    Some(candidate)
}

/// 去掉空白後不到兩個字，或只剩類型詞、沒有主題。
fn candidate_refused(candidate: &str) -> bool {
    let chars = candidate.chars().filter(|c| !c.is_whitespace()).count();
    if chars < 2 {
        return true;
    }
    !crate::facts::kinds_for_query(candidate).is_empty()
        && crate::facts::topic_constraint(candidate).is_none()
}

/// 封閉問句詞。加字之前先看 [`retry_candidate`] 上面為什麼不收。
/// 「哪個」「哪一個」要整段在這張表裡；只留「哪」會切在詞中間。問地點的「哪裡」
/// 另在 [`WHERE_WORDS`]。口語開頭不在這裡，見 [`SPOKEN_LEAD_INS`]。
const QUESTION_WORDS: &[&str] = &[
    "為什麼",
    "为什么",
    "為何",
    "为何",
    "怎麼",
    "怎麽",
    "怎么",
    "怎樣",
    "怎样",
    "如何",
    "什麼",
    "什麽",
    "什么",
    "甚麼",
    "啥",
    "哪個",
    "哪个",
    "哪些",
    "哪一個",
    "哪一个",
    "哪位",
    "誰",
    "谁",
    "多少",
    "what",
    "how",
    "why",
    "where",
    "who",
    "which",
];

/// 問地點的中文問句詞。和 [`QUESTION_WORDS`] 一樣切，緊鄰的問法一起算進來，
/// 見 [`widen_where`]。「哪」單獨一個字也收（「去哪找」）；同一位置取最長，所以
/// 「哪個」「哪些」照舊是 [`QUESTION_WORDS`] 的字。英文的 where 留在那張表：
/// 這裡前後的問法都是中文。「哪個地方」整段收：只切「哪個」，「哪個地方有月報連結」
/// 會剩「地方有月報連結」。開頭的「什麼地方」收了也到不了這裡：[`question::terms`]
/// 先把「什麼」當虛字剝掉。
const WHERE_WORDS: &[&str] = &[
    "哪裡",
    "哪裏",
    "哪里",
    "哪兒",
    "哪儿",
    "哪邊",
    "哪边",
    "哪",
    "哪個地方",
    "哪个地方",
];

/// [`WHERE_WORDS`] 前面緊接的「去」「到」「在」：「去哪裡找月報連結」的「去」和
/// 「哪裡」一起是問法。「到」「在」本來就是虛字，收進來是為了前面再接
/// [`WHERE_GO_MODALS`]：「月報連結可以在哪裡找到」。
const WHERE_GOES: &[&str] = &["去", "到", "在"];

/// [`WHERE_GOES`] 再前面的「可以」「應該」「該」。「要」「能」「會」「得」不收：它們
/// 常是名詞的最後一個字（「摘要」「功能」「晨會」「心得」），「晨會在哪裡開」切掉
/// 「會在」就只剩「晨」。
const WHERE_GO_MODALS: &[&str] = &["可以", "應該", "应该", "該", "该"];

/// [`WHERE_WORDS`] 後面緊接的找法：「哪裡找得到月報連結」「我在哪裡找到月報連結的」
/// 問的都是在哪裡。用過的索引看過「找得到」「找到」，不能交給它。「找到」不另收：
/// 拿掉「找」之後，「到」本來就是虛字。單獨的「看」也不收：它本來就是虛字，最後一次
/// [`question::terms`] 會剝掉開頭的它。收「看到」是為了前面接 [`WHERE_FIND_MODALS`]
/// 的「哪裡可以看到」。「查詢」「搜尋」在「哪裡」後面是找的動作；在句子開頭常是名詞
/// （「查詢結果」），所以不在 [`LOOK_HEADS`]。「查得到」「查到」不另收：切完「哪裡」，
/// 剩下開頭的「查得到」「可以查到」由 [`strip_looking`] 拿掉。
const WHERE_FINDS: &[&str] = &[
    "找得到",
    "找",
    "看得到",
    "看到",
    "查詢",
    "查询",
    "搜尋",
    "搜寻",
];

/// [`WHERE_FINDS`] 前面可以先隔的「可以」「能」「才」：「哪裡可以找到」「在哪裡
/// 才找得到」。後面沒有接找法就不算，「哪裡可以下載」的「可以」留著。
const WHERE_FIND_MODALS: &[&str] = &["可以", "才能", "能", "才"];

/// 他在說自己怎麼找，不是在說要找什麼：「找不到月報連結」「有沒有看到月報連結」
/// 「我想找月報連結」。畫面上寫的是「月報連結已更新」，不會寫他找的動作。這些說法在
/// 用過的索引裡看過，索引那一步分不出來，所以和「哪裡」前後的問法一樣，放寬時整段
/// 拿掉（[`strip_looking`]）。「有沒有看到月報連結」是兩個找法，一次拿掉一個。
///
/// 單獨一個字的「找」「看」「查」「搜」不收：它們常是名詞的第一個字（找零、看板、
/// 查核），單獨的「找」照舊交給索引。「查詢」「搜尋」「搜索」不收：「查詢結果」
/// 「搜尋欄位」是畫面上的名詞，拿掉會剩「結果」「欄位」。「看過」「找過」「查過」
/// 也不收：「查過期的發票」會剩「期的發票」。
const LOOK_HEADS: &[&str] = &[
    "找不到",
    "找不著",
    "找不着",
    "找得到",
    "找到",
    "看不到",
    "看得到",
    "看到",
    "查不到",
    "查得到",
    "查到",
    "搜不到",
    "搜得到",
    "搜一下",
    "尋找",
    "寻找",
    "想要找",
    "想要看",
    "想要查",
    "想找",
    "想看",
    "想查",
    "有沒有",
    "有没有",
];

/// [`LOOK_HEADS`] 前面可以先接的：「沒看到」「怎麼都找不到」「一直找不到」「可以
/// 查到」。後面沒有接找法就不算，「沒有回覆的郵件」照舊。請她幫忙的客氣話也在這裡：
/// 「能不能幫我找」「麻煩你幫我查」「請幫我找」（[`HELP_ASKS`]）。
const LOOK_HEAD_BEFORES: &[&str] = &[
    "沒有",
    "没有",
    "沒",
    "没",
    "能不能",
    "能",
    "可不可以",
    "可以",
    "都",
    "一直",
    "還是",
    "还是",
    "還",
    "还",
    "麻煩你",
    "麻煩妳",
    "麻烦你",
    "麻煩",
    "麻烦",
    "請你",
    "請妳",
    "请你",
    "請",
    "请",
];

/// 結尾的找法：「月報連結找不到」「月報連結不見了」「月報連結有沒有」。「查」不收：
/// 它在結尾常是名詞的最後一個字，「安全檢查不到」會剩「安全檢」。
const LOOK_TAILS: &[&str] = &[
    "找不到",
    "找不著",
    "找不着",
    "找得到",
    "找到",
    "看不到",
    "看得到",
    "看到",
    "不見",
    "不见",
    "有沒有",
    "有没有",
];

/// [`LOOK_TAILS`] 前面可以先接的。「都」「還」單獨不收：它們常是名詞的最後一個字
/// （首都、歸還），「首都找不到」會剩「首」。「還沒」整段收：「月報連結還沒找到」。
/// 客氣話和開頭那張一樣，只少了單獨的「能」「請」：「匯出功能找不到」「加班申請
/// 找不到」會剩「匯出功」「加班申」。
const LOOK_TAIL_BEFORES: &[&str] = &[
    "還沒",
    "还没",
    "沒有",
    "没有",
    "沒",
    "没",
    "一直",
    "還是",
    "还是",
    "能不能",
    "可不可以",
    "可以",
    "麻煩你",
    "麻煩妳",
    "麻烦你",
    "麻煩",
    "麻烦",
    "請你",
    "請妳",
    "请你",
];

/// 請她幫忙找：「幫我找月報連結」「幫忙查一下客服專線」「月報連結幫我找一下」。
/// 和 [`LOOK_HEADS`] 一樣，說的是要她做什麼，不是要找什麼，放寬時整段拿掉。
/// 後面要接 [`HELP_LOOKS`] 才算：「幫我看一下這個」剝完什麼都不剩，「幫我買」
/// 「幫忙的人」照舊。
const HELP_ASKS: &[&str] = &["幫我", "帮我", "幫忙", "帮忙", "替我"];

/// [`HELP_ASKS`] 後面的找法。單獨一個字的「找」「查」「搜」「看」在這裡收：前面是
/// 「幫我」，它們只會是動詞。
///
/// 開頭取最短的：「幫我找出差報告」要留下「出差報告」，「幫我查詢價單」要留下「詢價單」。
/// 第二個字是找法的一部分還是名詞的第一個字，這一步分不出來，交給索引那一步：「幫我查詢
/// 月報連結」剝完剩「詢月報連結」，索引沒看過「詢月」，會把「詢」拿掉。結尾沒有這個問題：
/// 「幫我」要緊接在找法前面，「月報連結幫我找找」只對得到「找找」，「月報連結幫我查詢一下」
/// 只對得到「查詢」。所以第一個字自己就是找法的（找找、找出來、找到、查查、查詢、搜尋），
/// 只有結尾用得到。「找到」是給「月報連結幫我找到了嗎」的：[`LOOK_TAILS`] 也有「找到」，
/// 只認得那一個的話，會剩「月報連結幫」。「查到」不收：結尾那張沒有它，「到」本來就是虛字。
/// 「看看」不收，後一個「看」本來就是虛字。單獨的「翻」不收：「幫我翻譯」會剩「譯」。
/// 「翻一下」「翻翻」整段收，前面沒有單獨的「翻」可以讓，開頭結尾都用得到。
const HELP_LOOKS: &[&str] = &[
    "找找",
    "找出來",
    "找到",
    "找",
    "查查",
    "查詢",
    "查询",
    "查",
    "搜尋",
    "搜寻",
    "搜索",
    "搜",
    "看",
    "翻一下",
    "翻翻",
];

/// 口語開頭。只給放寬用，不進 [`crate::facts::strip_fact_question_edges`]。
/// 中文整段、只認開頭、同一位置取最長；英文只認獨立的一個字，不認複數 s、
/// 不認連字號，見 [`ascii_lead_in_end`]。
const SPOKEN_LEAD_INS: &[&str] = &[
    "所以",
    "但是",
    "可是",
    "不過",
    "不过",
    "然後",
    "然后",
    "那麼",
    "那么",
    "而且",
    "還有",
    "还有",
    "另外",
    "如果",
    "到底",
    "究竟",
    "想問",
    "想问",
    "想請問",
    "想请问",
    "問一下",
    "问一下",
    "問你",
    "问你",
    "請教",
    "请教",
    "記得",
    "记得",
    "還記得",
    "还记得",
    "知道",
    // 「上次看到的月報連結」：「上次」在用過的索引裡看過，照原樣是必要條件，畫面上
    // 寫的卻是「月報連結已更新」。後面的「看到的」本來就是虛字。代價和「所以」一樣：
    // 後面只剩「那個人」「看到的東西」「的原因」時，看過的話改用「個人」「東西」「原因」
    // 去找（`asked_another_way.rs`）。
    "上次",
    "上一次",
    "之前",
    // 「最新的月報連結」「最後一次看到的月報連結」：「最新」「最後」和「上次」一樣是在說
    // 哪一次，畫面上不會寫在那個東西旁邊。後面緊接的「一次」「一版」「一期」「一份」「版本」
    // 整段收，不然會剩「一份的月報連結」；「最新版」也收。拿掉只是不當條件，不是改成照時間
    // 排：排序照舊先比字、同分才新的在前，最前面那一筆不一定是最新的。「最早」「第一次」
    // 不收：同分時名額滿了先被擠掉的是最早那幾筆，拿掉它就是去找另一題。「最後一個」不收：
    // 「最後一個月的帳單」會剩「月的帳單」。代價同上一段：後面只剩「結果」「進度」「一步」
    // 「東西」「那個人」時，看過的話改用「結果」「進度」「一步」「東西」「個人」去找。
    "最新",
    "最新版",
    "最新版本",
    "最新一版",
    "最新一期",
    "最新一份",
    "最新一次",
    "最後",
    "最後版本",
    "最後一版",
    "最後一期",
    "最後一份",
    "最後一次",
    "so",
    "but",
    "and",
    "then",
    "also",
];

/// 開頭是口語開頭就拿掉，回傳剩下的那段。不是開頭就 `None`。
fn strip_spoken_lead_in(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let (lower, orig_at) = crate::facts::lowercase_with_orig_bytes(trimmed);
    let mut best_end: Option<usize> = None;
    for word in SPOKEN_LEAD_INS {
        let end = if word.is_ascii() {
            let Some(end) = ascii_lead_in_end(trimmed, &lower, &orig_at, word) else {
                continue;
            };
            end
        } else if trimmed.starts_with(word) {
            word.len()
        } else {
            continue;
        };
        if end > 0 && best_end.is_none_or(|prev| end > prev) {
            best_end = Some(end);
        }
    }
    best_end.map(|end| &trimmed[end..])
}

/// 英文口語開頭只認一個獨立的字：後面接空白、中文、句讀（`,` `:` `;` `!` `?`）
/// 或整句結束。不借類型詞那支邊界：它認複數 s，會把 `SOS` 當成 so 切掉；
/// 連字號也算它的邊界，`So-net 帳單怎麼繳` 會剩「net 帳單」，在用過的索引上
/// 拿任意幾筆金額來湊。
fn ascii_lead_in_end(trimmed: &str, lower: &str, orig_at: &[usize], word: &str) -> Option<usize> {
    if !lower.starts_with(word) {
        return None;
    }
    let end = orig_at[word.len()];
    match trimmed[end..].chars().next() {
        None => Some(end),
        Some(c)
            if c.is_whitespace() || !c.is_ascii() || matches!(c, ',' | ':' | ';' | '!' | '?') =>
        {
            Some(end)
        }
        Some(_) => None,
    }
}

/// 英文問句詞後面倒裝的助動詞。「when is ERR_DEPLOY_42」的 is、「where can I find
/// the build log」的 can，和中文問句裡的「是」「有」「可以」一樣只是問法，不是他問的
/// 東西。只認緊接在問句詞後面的那一個，見 [`strip_english_inversion`]。
const ENGLISH_AUXILIARIES: &[&str] = &[
    "is",
    "are",
    "am",
    "was",
    "were",
    "do",
    "does",
    "did",
    "has",
    "have",
    "had",
    "can",
    "could",
    "will",
    "would",
    "shall",
    "should",
    "may",
    "might",
    "must",
    "isn't",
    "aren't",
    "wasn't",
    "weren't",
    "don't",
    "doesn't",
    "didn't",
    "hasn't",
    "haven't",
    "hadn't",
    "can't",
    "cannot",
    "couldn't",
    "won't",
    "wouldn't",
    "shouldn't",
    "mustn't",
];

/// 問句詞縮寫在一起的助動詞：where's、who're、what'd、when'll、how've。
const ENGLISH_CONTRACTIONS: &[&str] = &["s", "re", "d", "ll", "ve"];

/// 倒裝的助動詞後面緊接的主詞。全大寫的兩個字以上不算：「IT」是部門，不是 it。
const ENGLISH_SUBJECTS: &[&str] = &["i", "you", "we", "they", "he", "she", "it"];

/// 英文請她幫忙找（[`strip_english_request`]）開頭的「can you」「could you」。後面
/// 一定要接 you：「Will 的 PR」的 Will 不是在問她。
const ENGLISH_REQUEST_AUXILIARIES: &[&str] = &["can", "could", "would", "will"];

/// 英文的找法。兩個字的整段收：「look up」「search for」。
const ENGLISH_LOOKS: &[&[&str]] = &[
    &["look", "up"],
    &["look", "for"],
    &["search", "for"],
    &["pull", "up"],
    &["find"],
    &["search"],
    &["locate"],
    &["show"],
];

/// 英文問句的倒裝：開頭是問句詞（[`QUESTION_WORDS`] 和 [`crate::facts::WHEN_ASKS`]
/// 的英文），後面緊接一個助動詞，就連同助動詞、和它後面的一個主詞代名詞一起拿掉，
/// 回傳剩下的那段。「when is ERR_DEPLOY_42」剩「ERR_DEPLOY_42」，「where can I find
/// the build log」剩「find the build log」，下一圈 [`crate::facts::strip_fact_question_edges`]
/// 再拿掉 find、the。
///
/// 不是這個形狀就 `None`，問句詞照舊交給 [`cut_question_words`]：「how much is」
/// 「where exactly is」的問句詞後面不是助動詞。只看緊接的那一個，所以開頭不是問句詞
/// 的「Will 的 PR」「May 的帳單」不會被當成助動詞拿掉。
///
/// alpha.163 以前，問句詞切掉之後助動詞留在候選字裡，是必要條件：畫面上沒有 is 的
/// 「部署失敗 ERR_DEPLOY_42」，「when is ERR_DEPLOY_42」就空手；「where is the invoice」
/// 在沒看過 invoice 的索引上改用「is the」，拿任何一張有 is 的畫面來湊。
fn strip_english_inversion(text: &str) -> Option<&str> {
    let trimmed = text.trim_start();
    let (word, rest) = split_ascii_word(trimmed)?;
    let word = word.to_ascii_lowercase();
    let asks = QUESTION_WORDS
        .iter()
        .chain(crate::facts::WHEN_ASKS)
        .any(|w| w.is_ascii() && *w == word);
    if !asks {
        return None;
    }
    let after_aux = if let Some(contracted) = rest.strip_prefix(|c| matches!(c, '\'' | '’')) {
        let (tail, after) = split_ascii_word(contracted)?;
        if !ENGLISH_CONTRACTIONS.contains(&tail.to_ascii_lowercase().as_str()) {
            return None;
        }
        after
    } else {
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let (aux, after) = split_ascii_word(rest.trim_start())?;
        let aux = aux.to_ascii_lowercase().replace('’', "'");
        if !ENGLISH_AUXILIARIES.contains(&aux.as_str()) {
            return None;
        }
        after
    };
    if !after_aux.starts_with(char::is_whitespace) {
        return Some(after_aux);
    }
    let Some((subject, after)) = split_ascii_word(after_aux.trim_start()) else {
        return Some(after_aux);
    };
    let acronym = subject.len() > 1 && subject.chars().all(|c| c.is_ascii_uppercase());
    if !acronym && ENGLISH_SUBJECTS.contains(&subject.to_ascii_lowercase().as_str()) {
        Some(after)
    } else {
        Some(after_aux)
    }
}

/// 英文請她幫忙找：「can you find the build log」「could you please look up
/// ERR_DEPLOY_42」「help me find the build log」。和 [`HELP_ASKS`] 一樣，說的是要她
/// 做什麼，放寬時整段拿掉，回傳後面那段。「please」「can you」（[`ENGLISH_REQUEST_AUXILIARIES`]）
/// 「help」「help me」可以接好幾段、不管順序，最後一定要接 [`ENGLISH_LOOKS`]。前面沒有這
/// 幾段時，只收兩個字的找法（look up、search for）：單獨的 search、find 常是名詞的頭
/// （search results、Find My iPhone），照舊交給後面幾步。不是這個形狀就 `None`。
///
/// alpha.166 以前這些字留在候選字裡。索引看過 can 的話（隨便一張「I can do it」），
/// 「can you find the build log」頭尾都不拿，剝完和第一次查詢一樣，不放寬，空手；
/// 「can you find mars」改用「can」或「can you find」，拿一張不相干的畫面來湊。
fn strip_english_request(text: &str) -> Option<&str> {
    let mut rest = text;
    let mut asked = false;
    loop {
        let next = after_ascii_word(rest, "please")
            .or_else(|| {
                let (aux, after) = split_ascii_word(rest.trim_start())?;
                ENGLISH_REQUEST_AUXILIARIES
                    .iter()
                    .any(|w| aux.eq_ignore_ascii_case(w))
                    .then(|| after_ascii_word(after, "you"))?
            })
            .or_else(|| {
                after_ascii_word(rest, "help")
                    .map(|after| after_ascii_word(after, "me").unwrap_or(after))
            });
        let Some(after) = next else {
            break;
        };
        rest = after;
        asked = true;
    }
    ENGLISH_LOOKS
        .iter()
        .filter(|words| asked || words.len() > 1)
        .filter_map(|words| {
            words
                .iter()
                .try_fold(rest, |at, word| after_ascii_word(at, word))
        })
        .min_by_key(|after| after.len())
}

/// `text` 開頭（空白先略過）是獨立的英文字 `word`（不分大小寫），回傳它後面那段。
fn after_ascii_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let (first, after) = split_ascii_word(text.trim_start())?;
    first.eq_ignore_ascii_case(word).then_some(after)
}

/// 開頭一個英文字，和它後面的字。字母開頭，中間可以有一個撇號接字母（isn't、
/// can’t）；後面要是結尾、空白、非 ASCII 或句讀（`,` `:` `;` `!` `?`），和
/// [`ascii_lead_in_end`] 同一種邊界：`is_valid`、`is-it` 不是 is。撇號後面是縮寫
/// 的時候（where's）也回傳到撇號為止，由呼叫端決定要不要吃掉它。
fn split_ascii_word(text: &str) -> Option<(&str, &str)> {
    let letters = |s: &str| {
        s.char_indices()
            .find(|(_, c)| !c.is_ascii_alphabetic())
            .map_or(s.len(), |(at, _)| at)
    };
    let mut end = letters(text);
    if end == 0 {
        return None;
    }
    // 撇號後面接 t 才是否定（isn't、can’t）；其他縮寫留給呼叫端。
    let rest = &text[end..];
    if let Some(apostrophe) = rest.chars().next().filter(|c| matches!(c, '\'' | '’')) {
        let after = &rest[apostrophe.len_utf8()..];
        let tail = letters(after);
        if tail > 0 && after[..tail].eq_ignore_ascii_case("t") {
            end += apostrophe.len_utf8() + tail;
        }
    }
    match text[end..].chars().next() {
        None => {}
        Some(c)
            if c.is_whitespace()
                || !c.is_ascii()
                || matches!(c, ',' | ':' | ';' | '!' | '?' | '\'' | '’') => {}
        Some(_) => return None,
    }
    Some((&text[..end], &text[end..]))
}

/// [`peel_retry`] 剝完的字。
struct Peeled<'q> {
    /// 空字串表示沒有東西可找。
    text: &'q str,
    /// 剝的時候拿掉了尾巴的「時間」（[`TAIL_ASKS`]）。
    tail_when: AsksWhen,
}

/// 口語開頭、英文問句的倒裝（[`strip_english_inversion`]）、英文請她幫忙找
/// （[`strip_english_request`]）、找法（[`strip_looking`]）、頭尾問句用語、問句詞、
/// 尾巴的問法名詞（[`TAIL_ASKS`]），再一次 [`question::terms`]。
fn peel_retry(terms: &str) -> Peeled<'_> {
    let mut current = terms;
    // 口語開頭至少一個字、倒裝至少問句詞加助動詞，拿掉之後一定比這一圈開始時短；
    // 長度有下界，所以迴圈一定結束。沒有變短就停，避免空詞在原地打轉。
    // 先看原樣開頭：`question::terms` 會把虛字「到」「那」從「到底」「那麼」的頭上拿掉，
    // 也會把 what 當虛字拿掉，「what does」就認不出是倒裝。
    let strip_head = |text| {
        strip_spoken_lead_in(text)
            .or_else(|| strip_english_inversion(text))
            .or_else(|| strip_english_request(text))
            .or_else(|| strip_looking(text))
    };
    loop {
        let before = current;
        if let Some(rest) = strip_head(current) {
            if rest.len() >= before.len() {
                break;
            }
            current = rest;
            continue;
        }
        let termed = question::terms(current);
        let edged = crate::facts::strip_fact_question_edges(termed);
        let Some(rest) = strip_head(edged) else {
            current = edged;
            break;
        };
        if rest.len() >= before.len() {
            current = edged;
            break;
        }
        current = rest;
    }
    let mut cut = cut_question_words(current);
    // 問句詞拿掉之後露出來的找法：「為什麼找不到月報連結」「月報連結找不到怎麼辦」。
    while let Some(rest) = strip_looking(cut) {
        cut = rest;
    }
    let (cut, tail_when) = cut_tail_asks(cut);
    let text = if question::only_filler(cut) {
        ""
    } else {
        question::terms(cut)
    };
    Peeled { text, tail_when }
}

#[cfg(test)]
fn peel_retry_terms(terms: &str) -> &str {
    peel_retry(terms).text
}

/// 問句尾巴的名詞說法：「部署失敗的時間」就是「部署失敗什麼時候」，「部署失敗的
/// 原因」就是「為什麼部署失敗」。放寬時和問句詞（[`QUESTION_WORDS`]、
/// [`crate::facts::WHEN_ASKS`]）一樣切掉。只認尾巴，前面也要還有內容：「時間軸」
/// 「時間表」「原因分析」不是在問時間或原因，照舊不切；只剩「時間」「原因」也不切：
/// 「到底什麼原因」「上次的原因」和第一次查詢的「什麼原因」一樣拿「原因」去找，
/// 不會因為前面多了口語開頭就什麼都不找。
///
/// alpha.162 以前這兩個詞留在候選字裡，是必要條件。「時間」是類型詞，索引那一步碰到
/// 就停，所以「部署失敗的時間」在三份背景上都空手；「原因」在用過的索引裡看過，
/// 「部署失敗的原因」只有沒背景時找得到（那時「原因」沒看過，被當成尾巴拿掉）。
/// 「部署失敗是什麼時候」「為什麼部署失敗」三份都找得到：同一件事換一個問法就答不出來。
///
/// 「時間」照「什麼時候」講明底下的時間是記下的時候（[`AsksWhen`]）。理由和代價
/// 同 [`crate::facts::WHEN_ASKS`]：錄影機對「什麼時候」本來就有答案，就是她記下它的
/// 那一刻；問的是還沒到的事（「開會時間」而畫面上沒寫日期），找到的是她看到「開會」
/// 那幾張畫面的時間。「期限」「日期」不收：截圖的時間不是期限，也不是帳單上的日期。
const TAIL_ASKS: &[(&str, AsksWhen)] = &[("時間", AsksWhen(true)), ("原因", AsksWhen(false))];

/// 尾巴是 [`TAIL_ASKS`] 的名詞、前面還有內容，就拿掉那個名詞，可以連著拿
/// （「部署失敗原因的時間」剩「部署失敗」）。回傳剩下的字，和拿掉的裡面有沒有「時間」。
fn cut_tail_asks(text: &str) -> (&str, AsksWhen) {
    let mut rest = text;
    let mut when = false;
    loop {
        let termed = question::terms(rest);
        let Some(&(word, AsksWhen(asks))) =
            TAIL_ASKS.iter().find(|(word, _)| termed.ends_with(word))
        else {
            return (rest, AsksWhen(when));
        };
        let before = &termed[..termed.len() - word.len()];
        if question::only_filler(before) {
            return (rest, AsksWhen(when));
        }
        rest = before;
        when |= asks;
    }
}

/// 由左往右第一個問句詞；落在類型詞裡的跳過，問時間的不跳。問地點的連同前後
/// 緊接的問法一起算（[`widen_where`]）。前面有內容就留下前面；前面只有虛字就拿掉
/// 這個詞，繼續看後面。
fn cut_question_words(text: &str) -> &str {
    let (lower, orig_at) = crate::facts::lowercase_with_orig_bytes(text);
    let mut search_from = 0;
    loop {
        let Some(found) = find_question_word(&lower[search_from..]) else {
            return text;
        };
        let abs_lo = search_from + found.lo;
        let abs_hi = search_from + found.hi;
        // 問時間的字自己也是類型詞，所以要先看它：不先看的話，下一行會把它當成
        // 「多少錢」那一種跳過去。
        if found.kind != QuestionKind::When
            && crate::facts::condition_is_kind_word(text, orig_at[abs_lo], orig_at[abs_hi])
        {
            search_from = abs_hi;
            continue;
        }
        let (abs_lo, abs_hi) = match found.kind {
            QuestionKind::Where => widen_where(&lower, abs_lo, abs_hi),
            QuestionKind::Plain | QuestionKind::When => (abs_lo, abs_hi),
        };
        let orig_lo = orig_at[abs_lo];
        let orig_hi = orig_at[abs_hi];
        if question::only_filler(&text[..orig_lo]) {
            return cut_question_words(&text[orig_hi..]);
        }
        return &text[..orig_lo];
    }
}

/// [`find_question_word`] 找到的那一個。`lo`／`hi` 是 `lower` 的 byte 範圍。
struct FoundQuestionWord {
    lo: usize,
    hi: usize,
    kind: QuestionKind,
}

/// 問句詞在哪一張表上。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuestionKind {
    /// [`QUESTION_WORDS`]。
    Plain,
    /// [`WHERE_WORDS`]。
    Where,
    /// [`crate::facts::WHEN_ASKS`]。
    When,
}

/// `lower` 裡最左邊的問句詞，同一位置取最長的：「什麼時候」贏過「什麼」。
fn find_question_word(lower: &str) -> Option<FoundQuestionWord> {
    let words = QUESTION_WORDS
        .iter()
        .map(|word| (*word, QuestionKind::Plain))
        .chain(WHERE_WORDS.iter().map(|word| (*word, QuestionKind::Where)))
        .chain(
            crate::facts::WHEN_ASKS
                .iter()
                .map(|word| (*word, QuestionKind::When)),
        );
    let mut best: Option<FoundQuestionWord> = None;
    let mut i = 0;
    while i < lower.len() {
        if best.as_ref().is_some_and(|found| i > found.lo) {
            break;
        }
        for (word, kind) in words.clone() {
            let Some(end) = crate::facts::kind_word_match_end(lower, word, i) else {
                continue;
            };
            let replace = best.as_ref().is_none_or(|found| {
                i < found.lo || (i == found.lo && end - i > found.hi - found.lo)
            });
            if replace {
                best = Some(FoundQuestionWord {
                    lo: i,
                    hi: end,
                    kind,
                });
            }
        }
        let ch = lower[i..].chars().next().expect("i 在字元邊界");
        i += ch.len_utf8();
    }
    best
}

/// [`WHERE_WORDS`] 連同前後緊接的問法：前面的 [`WHERE_GOES`]，再往前至多一個
/// [`WHERE_GO_MODALS`]；後面的 [`WHERE_FINDS`]，中間可以先隔一個
/// [`WHERE_FIND_MODALS`]。`lo..hi` 是問句詞在 `lower` 的 byte 範圍。
fn widen_where(lower: &str, lo: usize, hi: usize) -> (usize, usize) {
    let mut lo = lo;
    if let Some(go) = longest_suffix(&lower[..lo], WHERE_GOES) {
        lo -= go;
        lo -= longest_suffix(&lower[..lo], WHERE_GO_MODALS).unwrap_or(0);
    }
    let modal = longest_prefix(&lower[hi..], WHERE_FIND_MODALS).unwrap_or(0);
    let hi = match where_find_len(&lower[hi + modal..]) {
        Some(find) => hi + modal + find,
        None => hi,
    };
    (lo, hi)
}

/// `rest` 開頭的 [`WHERE_FINDS`] 的 byte 長度。找法在句尾的時候，最後的虛字已經被
/// [`question::terms`] 剝掉了：「哪裡找得到」到這裡是「哪裡找得」，「哪裡可以看到」
/// 是「哪裡可以」。整段剩下的是某個找法少了尾巴的虛字，也算。
fn where_find_len(rest: &str) -> Option<usize> {
    WHERE_FINDS
        .iter()
        .filter_map(|find| {
            if rest.starts_with(find) {
                Some(find.len())
            } else if find.starts_with(rest) && question::only_filler(&find[rest.len()..]) {
                Some(rest.len())
            } else {
                None
            }
        })
        .max()
}

/// `text` 結尾對得上的 `words` 裡最長那個的 byte 長度。
fn longest_suffix(text: &str, words: &[&str]) -> Option<usize> {
    words
        .iter()
        .filter(|word| text.ends_with(**word))
        .map(|word| word.len())
        .max()
}

/// `text` 開頭對得上的 `words` 裡最長那個的 byte 長度。
fn longest_prefix(text: &str, words: &[&str]) -> Option<usize> {
    words
        .iter()
        .filter(|word| text.starts_with(**word))
        .map(|word| word.len())
        .max()
}

/// `text` 開頭的 [`HELP_ASKS`] 加 [`HELP_LOOKS`] 的 byte 長度。找法取最短的，理由在
/// [`HELP_LOOKS`]。
fn help_look_prefix(text: &str) -> Option<usize> {
    let ask = longest_prefix(text, HELP_ASKS)?;
    HELP_LOOKS
        .iter()
        .filter(|look| text[ask..].starts_with(**look))
        .map(|look| ask + look.len())
        .min()
}

/// `text` 結尾的 [`HELP_ASKS`] 加 [`HELP_LOOKS`] 的 byte 長度。
fn help_look_suffix(text: &str) -> Option<usize> {
    HELP_LOOKS
        .iter()
        .filter(|look| text.ends_with(**look))
        .filter_map(|look| {
            longest_suffix(&text[..text.len() - look.len()], HELP_ASKS).map(|ask| ask + look.len())
        })
        .max()
}

/// 開頭或結尾的一個找法（[`LOOK_HEADS`]、[`LOOK_TAILS`]，或請她幫忙找的
/// [`HELP_ASKS`] 加 [`HELP_LOOKS`]）拿掉，回傳剩下的；沒有就
/// `None`。開頭那一個前面、結尾那一個後面只能是虛字：「我看不到月報連結」「月報
/// 連結不見了」。結尾那一個前面不能緊接著「哪裡」：「月報連結可以在哪裡找到」的
/// 「找到」是「哪裡」的找法，留給 [`widen_where`]；先拿掉的話，問句頭尾那張表會把
/// 「在哪裡」切走，留下「可以」。要在原句上認：[`question::terms`] 把「看」當
/// 虛字剝掉，「看不到月報連結」會剩「不到月報連結」。
fn strip_looking(text: &str) -> Option<&str> {
    look_head_end(text)
        .map(|end| &text[end..])
        .or_else(|| look_tail_start(text).map(|start| &text[..start]))
}

/// 開頭那一個找法結束的位置。
fn look_head_end(text: &str) -> Option<usize> {
    for (at, _) in text.char_indices() {
        if !question::only_filler(&text[..at]) {
            continue;
        }
        let rest = &text[at..];
        let mut before = 0;
        while let Some(len) = longest_prefix(&rest[before..], LOOK_HEAD_BEFORES) {
            before += len;
        }
        let look = &rest[before..];
        if let Some(len) = longest_prefix(look, LOOK_HEADS).max(help_look_prefix(look)) {
            return Some(at + before + len);
        }
    }
    None
}

/// 結尾那一個找法開始的位置。
fn look_tail_start(text: &str) -> Option<usize> {
    let ends = text
        .char_indices()
        .map(|(at, _)| at)
        .chain([text.len()])
        .rev();
    for end in ends {
        if !question::only_filler(&text[end..]) {
            continue;
        }
        let Some(len) =
            longest_suffix(&text[..end], LOOK_TAILS).max(help_look_suffix(&text[..end]))
        else {
            continue;
        };
        let mut start = end - len;
        if longest_suffix(&text[..start], WHERE_WORDS).is_some() {
            return None;
        }
        while let Some(len) = longest_suffix(&text[..start], LOOK_TAIL_BEFORES) {
            start -= len;
        }
        return Some(start);
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetrievalProfile {
    /// 文字檢索產品路徑；不是 raw FTS，必要時仍會走正確性用的 LIKE fallback。
    TextOnly,
    /// 文字檢索之前先列出規則抽出的 L1 facts，和目前產品畫面相同。
    TextAndFacts,
    /// 文字 + facts，再加上活動級章節。章節是一個範圍，不是單一時刻。
    TextFactsAndSession,
}

impl RetrievalProfile {
    pub fn name(self) -> &'static str {
        match self {
            Self::TextOnly => "baseline_text",
            Self::TextAndFacts => "facts",
            Self::TextFactsAndSession => "facts_session",
        }
    }

    pub fn wants_facts(self) -> bool {
        matches!(self, Self::TextAndFacts | Self::TextFactsAndSession)
    }

    pub fn wants_session(self) -> bool {
        matches!(self, Self::TextFactsAndSession)
    }

    pub fn retrieve(self, db: &mut Db, question: &str, limit: usize) -> Result<Retrieval> {
        self.retrieve_at(db, question, RetrievalLimits::same(limit), crate::now_ms())
    }

    pub fn retrieve_with_limits(
        self,
        db: &mut Db,
        question: &str,
        limits: RetrievalLimits,
    ) -> Result<Retrieval> {
        self.retrieve_at(db, question, limits, crate::now_ms())
    }

    /// `now` 是解「昨天」用的鐘。產品路徑傳 [`crate::now_ms`]；評測傳語料終點。
    pub fn retrieve_at(
        self,
        db: &mut Db,
        question: &str,
        limits: RetrievalLimits,
        now: Millis,
    ) -> Result<Retrieval> {
        self.retrieve_for_question_at(db, question, question, limits, now)
    }

    /// CLI 可以改寫檢索詞，但原問題指定的日期優先；整題共用同一個時鐘。
    pub fn retrieve_for_question_at(
        self,
        db: &mut Db,
        query: &str,
        question: &str,
        limits: RetrievalLimits,
        now: Millis,
    ) -> Result<Retrieval> {
        ensure!(
            limits.answers > 0 && limits.text > 0,
            "retrieval limits 必須大於 0"
        );
        ensure!(!question.trim().is_empty(), "retrieval question 不可為空");
        ensure!(!query.trim().is_empty(), "retrieval query 不可為空");

        // CLI 可以換查詢字，但不能替一個沒說主題的請求補出「可以」之類的主題。
        // 仍先用原句完整比對；真的看過那句話就會回原文。空手後同一條
        // help_request_without_subject 防線會阻止拿客氣話放寬。
        let query = if help_request_without_subject(question) {
            question
        } else {
            query
        };
        let shape = question::shape(query);
        let range =
            question::time_range(question, now).or_else(|| question::time_range(query, now));
        let mut activities = Vec::new();
        let mut activities_truncated = false;
        if self.wants_session()
            && let Some((_, acts)) = db.chapters_for_question(question, now)?
        {
            activities_truncated = acts.len() > limits.text;
            activities = acts;
            activities.truncate(limits.text);
        }

        let mut searched = None;
        let (terms, answer_set, mut hits) = match shape {
            Shape::Recent | Shape::Range => {
                let hits = match range.as_ref() {
                    Some(range) => db.chunks_in_range(range.from, range.to, limits.text + 1)?,
                    None if shape == Shape::Recent => db.recent(limits.text + 1)?,
                    None => Vec::new(),
                };
                (None, Default::default(), hits)
            }
            Shape::Keywords => {
                let (original, changed) = question::terms_with_retreat(query);
                let mut terms = original.to_string();
                searched = changed.then(|| SearchAdjustment::Glued(terms.clone()));
                let mut answer_set = if self.wants_facts() {
                    answers_during(db, query, limits.answers, range.as_ref())?
                } else {
                    Default::default()
                };
                let mut hits = db.search_during(&terms, limits.text + 1, range.as_ref())?;
                // 保留所有既有命中的答案與排序；facts、原文與章節都空手才放寬。
                if answer_set.items.is_empty()
                    && hits.is_empty()
                    && activities.is_empty()
                    && let Some(plan) = relax_plan(db, query)?
                {
                    let wants_facts = self.wants_facts();
                    let asks_when = plan.asks_when;
                    let search = |db: &Db, candidate: &str| -> Result<(Answers, Vec<SearchHit>)> {
                        let answers = if wants_facts {
                            answers_during(db, candidate, limits.answers, range.as_ref())?
                        } else {
                            Default::default()
                        };
                        let hits =
                            db.search_indexed_during(candidate, limits.text + 1, range.as_ref())?;
                        Ok((answers, hits))
                    };
                    let has_any = |(answers, hits): &(Answers, Vec<SearchHit>)| {
                        !answers.items.is_empty() || !hits.is_empty()
                    };
                    let mut relaxed = None;
                    if let Some(candidate) = plan.indexed {
                        let result = search(db, &candidate)?;
                        relaxed = Some((candidate, result));
                    }
                    // 上一步找得到就不切段。切段也空手，照舊報上一步的候選字。
                    if !relaxed.as_ref().is_some_and(|(_, result)| has_any(result))
                        && let Some(candidate) = plan.joint
                    {
                        let result = search(db, &candidate)?;
                        if has_any(&result) {
                            relaxed = Some((candidate, result));
                        }
                    }
                    if let Some((candidate, (answers, relaxed_hits))) = relaxed {
                        terms = candidate;
                        answer_set = answers;
                        hits = relaxed_hits;
                        // 候選字裡不會再有問時間的字：`cut_question_words` 碰到就切，
                        // 尾巴的「時間」由 `cut_tail_asks` 切。
                        // 「底下每一筆的時間」只在底下有東西時講，空手就是籠統那一句。
                        let found = !answer_set.items.is_empty() || !hits.is_empty();
                        searched = Some(if found && asks_when.0 {
                            SearchAdjustment::RelaxedWhen(terms.clone())
                        } else {
                            SearchAdjustment::Relaxed(terms.clone())
                        });
                    }
                }
                (Some(terms), answer_set, hits)
            }
        };

        let hits_truncated = hits.len() > limits.text;
        hits.truncate(limits.text);

        let needs_subject = help_request_without_subject(question)
            && answer_set.items.is_empty()
            && hits.is_empty()
            && activities.is_empty();

        Ok(Retrieval {
            profile: self,
            shape,
            time_range: range,
            terms,
            searched,
            needs_subject,
            answers: answer_set.items,
            hits,
            activities,
            answers_truncated: answer_set.truncated,
            hits_truncated,
            activities_truncated,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetrievalLimits {
    pub answers: usize,
    pub text: usize,
}

impl RetrievalLimits {
    pub const fn new(answers: usize, text: usize) -> Self {
        Self { answers, text }
    }

    pub const fn same(limit: usize) -> Self {
        Self::new(limit, limit)
    }
}

#[derive(Debug, Clone)]
pub struct Retrieval {
    pub profile: RetrievalProfile,
    pub shape: Shape,
    /// 真正交給資料庫的時間窗；空結果的掃描說明也要使用同一個範圍。
    pub time_range: Option<question::TimeRange>,
    /// `None` 代表時間題，沒有拿任何字去比對。
    pub terms: Option<String>,
    /// 退格或空結果後的索引放寬，實際比對的字。呼叫端不可從原問句重算。
    pub searched: Option<SearchAdjustment>,
    /// 原句只是在請她幫忙、沒有查找主題，而且完整原句也沒有命中。
    /// `false` 不代表她已看過主題；一般空結果仍由 blind spots 解釋。
    pub needs_subject: bool,
    pub answers: Vec<Answer>,
    pub hits: Vec<SearchHit>,
    /// 活動級章節。只有 [`RetrievalProfile::TextFactsAndSession`] 會填。
    /// 沒認到時間範圍是空的（沒去算）；認到但切不出來也是空的——兩者靠
    /// [`crate::db::Db::chapters_for_question`] 的 `Option` 在呼叫端分開。
    pub activities: Vec<Activity>,
    pub answers_truncated: bool,
    pub hits_truncated: bool,
    pub activities_truncated: bool,
}

impl Retrieval {
    pub fn truncated(&self) -> bool {
        self.answers_truncated || self.hits_truncated || self.activities_truncated
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FocusSnapshot, FrameCapture, OcrBlock};

    /// 索引改過的候選字，和它停在原字串的哪裡。
    fn kept(text: &str, end: usize) -> IndexedCandidate {
        IndexedCandidate::Changed(Kept {
            text: text.into(),
            end,
        })
    }

    /// 空手之後會依序拿去找的每一串字，兩步都算。產品路徑用的是同一個
    /// [`relax_plan`]，這裡只是把它攤平。
    fn tries(db: &Db, query: &str) -> Vec<String> {
        relax_plan(db, query)
            .unwrap()
            .map(|plan| plan.indexed.into_iter().chain(plan.joint).collect())
            .unwrap_or_default()
    }

    /// 切段只看字，不問資料庫。
    #[test]
    fn a_joint_keeps_every_piece_of_two_or_more_and_drops_single_characters() {
        for (base, want) in [
            ("改了月報連結", "月報連結"),
            ("更新了月報連結", "更新 月報連結"),
            ("月報的連結", "月報 連結"),
            ("客服，退款的專線", "客服 退款 專線"),
            ("is the release candidate", "is release candidate"),
            // 英文的接頭和「的」一樣切開；整段等於那個字才算。
            ("release candidate for alpha", "release candidate alpha"),
            ("contract with the vendor", "contract vendor"),
            ("log For Orion", "log Orion"),
            ("format of the log", "format log"),
            // `question::terms` 已經把「目的」句尾的「的」剝掉了，「目」只剩一個字。
            ("部署失敗的目", "部署失敗"),
            // 「的」「了」在別的詞裡的照切。
            ("受不了部署失敗", "受不 部署失敗"),
        ] {
            assert_eq!(joint_retry(base, &[]).as_deref(), Some(want), "{base}");
        }
    }

    #[test]
    fn a_word_that_holds_a_joint_is_not_split() {
        assert_eq!(
            joint_retry("出差的目的地", &[]).as_deref(),
            Some("出差 目的地")
        );
        assert_eq!(
            joint_retry("我想了解部署", &[]).as_deref(),
            Some("想了解部署")
        );
    }

    #[test]
    fn a_joint_never_retries_what_was_tried_or_what_is_refused() {
        // 和第一次查詢或上一步一樣。
        assert_eq!(
            joint_retry("客服 退款 專線", &[Some("客服 退款 專線")]),
            None
        );
        assert_eq!(joint_retry("月報的連結", &[None, Some("月報 連結")]), None);
        // 只剩類型詞。
        assert_eq!(joint_retry("我的電話", &[]), None);
        // 只剩一個字、或全是虛字。
        assert_eq!(joint_retry("改了", &[]), None);
        assert_eq!(joint_retry("是的 the", &[]), None);
    }

    /// 呼叫端把第一次查詢那一串也算進「找過」：切出來和原句一樣就不再找。
    #[test]
    fn a_joint_equal_to_the_first_query_is_not_tried() {
        let db = db_with_bill();
        assert!(
            !db.indexed_term_exists("退款").unwrap(),
            "前提：沒看過「退款」"
        );
        assert_eq!(tries(&db, "客服 退款 專線"), Vec::<String>::new());
    }

    /// 上一步已經找過一樣的字（而且空手，才會輪到切段），不再找一次。
    #[test]
    fn a_joint_equal_to_the_previous_candidate_is_not_tried_twice() {
        let db = db_with_bill();
        assert!(
            !db.indexed_term_exists("改了").unwrap(),
            "前提：沒看過「改了」，上一步才會拿掉它"
        );
        assert_eq!(tries(&db, "誰改了客服專線"), vec!["客服專線".to_string()]);
    }

    /// 桌面收到的就是這個形狀：`kind` 決定畫哪一句，`terms` 是實際拿去找的字。
    /// 多一種就要在 `app.js` 多一句，`check-pet-says-why.mjs` 會逐種對字。
    #[test]
    fn every_adjustment_serializes_as_kind_and_terms() {
        for (adjustment, kind) in [
            (SearchAdjustment::Glued("個板".into()), "glued"),
            (SearchAdjustment::Relaxed("客服電話".into()), "relaxed"),
            (
                SearchAdjustment::RelaxedWhen("ERR_DEPLOY_42".into()),
                "relaxed_when",
            ),
        ] {
            let terms = match &adjustment {
                SearchAdjustment::Glued(x)
                | SearchAdjustment::Relaxed(x)
                | SearchAdjustment::RelaxedWhen(x) => x.clone(),
            };
            assert_eq!(
                serde_json::to_value(&adjustment).unwrap(),
                serde_json::json!({"kind": kind, "terms": terms})
            );
        }
    }

    #[test]
    fn relaxed_when_says_what_relaxed_says_and_then_which_time() {
        let plain = SearchAdjustment::Relaxed("ERR_DEPLOY_42".into()).message();
        let when = SearchAdjustment::RelaxedWhen("ERR_DEPLOY_42".into()).message();
        assert_eq!(
            when,
            format!("{plain}底下每一筆的時間，是我記下那一筆的時候。")
        );
    }

    fn db_with_bill() -> Db {
        let mut db = Db::open_in_memory().expect("db");
        let session = db.start_session("test", "test").expect("session");
        db.insert_frame(
            session,
            &FrameCapture {
                assistive: Vec::new(),
                ts: 100,
                monitor: 0,
                width: 800,
                height: 600,
                dhash: 1,
                image: None,
                image_ext: "png",
                ocr: vec![OcrBlock {
                    text: "客服專線 0800-000-123".into(),
                    x: 0,
                    y: 0,
                    w: 300,
                    h: 20,
                    confidence: 1.0,
                }],
                focus: FocusSnapshot::default(),
            },
            None,
            0,
        )
        .expect("frame");
        db
    }

    fn generated_noise(db: &Db, count: usize) -> Vec<String> {
        let mut out = Vec::new();
        for code in 0x4e00..0x9fff {
            let a = char::from_u32(code).unwrap();
            let b = char::from_u32(code + 1).unwrap();
            let noise = format!("{a}{b}{a}");
            if question::terms(&noise) == noise
                && !db.indexed_term_exists(&format!("{a}{b}")).unwrap()
                && !db.indexed_term_exists(&format!("{b}{a}")).unwrap()
                && !db.indexed_term_exists(&format!("{a}客")).unwrap()
            {
                out.push(noise);
                if out.len() == count {
                    return out;
                }
            }
        }
        panic!("沒有產生足夠的零命中雜訊");
    }

    #[test]
    fn generated_zero_gram_prefixes_preserve_evidence() {
        let corpus: crate::replay::Corpus = serde_json::from_str(include_str!(
            "../../../scenarios/recall-baseline.corpus.json"
        ))
        .unwrap();
        let mut db = Db::open_in_memory().unwrap();
        db.import_replay(&corpus, 100).unwrap();
        let noises = generated_noise(&db, 32);
        assert_eq!(noises.len(), 32);
        for noise in noises {
            for base in ["客服電話", "ERR_DEPLOY_42"] {
                let original = RetrievalProfile::TextAndFacts
                    .retrieve(&mut db, base, 5)
                    .unwrap();
                assert!(!original.answers.is_empty() || !original.hits.is_empty());
                let query = if base == "客服電話" {
                    format!("{noise}{base}")
                } else {
                    format!("{noise} {base}")
                };
                let found = RetrievalProfile::TextAndFacts
                    .retrieve(&mut db, &query, 5)
                    .unwrap();
                assert_eq!(
                    format!("{:?}", found.answers),
                    format!("{:?}", original.answers),
                    "{query}"
                );
                assert_eq!(
                    format!("{:?}", found.hits),
                    format!("{:?}", original.hits),
                    "{query}"
                );
                assert_eq!(
                    found.searched,
                    Some(SearchAdjustment::Relaxed(base.into())),
                    "{query}"
                );
            }
        }
    }

    #[test]
    fn indexed_noise_remains_a_required_condition() {
        let mut db = db_with_bill();
        let noise = generated_noise(&db, 1).pop().unwrap();
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 200, &noise).unwrap();
        assert!(db.indexed_term_exists(&noise).unwrap());
        for query in [format!("{noise} 客服電話"), format!("{noise} 客服專線")] {
            let result = RetrievalProfile::TextAndFacts
                .retrieve(&mut db, &query, 5)
                .unwrap();
            assert!(
                result.answers.is_empty() && result.hits.is_empty(),
                "{query}"
            );
            assert_eq!(result.searched, None, "存在的條件不可丟掉");
        }
    }

    #[test]
    fn all_zero_topic_never_becomes_an_unconstrained_fact_query() {
        let mut db = db_with_bill();
        for noise in generated_noise(&db, 8) {
            let query = format!("{noise}電話");
            let result = RetrievalProfile::TextAndFacts
                .retrieve(&mut db, &query, 5)
                .unwrap();
            assert!(
                result.answers.is_empty() && result.hits.is_empty(),
                "{query}"
            );
            assert_eq!(result.searched, None);
        }
    }

    #[test]
    fn phrasing_never_replaces_an_existing_session_answer() {
        let corpus: crate::replay::Corpus = serde_json::from_str(include_str!(
            "../../../scenarios/recall-baseline.corpus.json"
        ))
        .unwrap();
        let mut db = Db::open_in_memory().unwrap();
        let now = crate::now_ms();
        let noon = question::time_range("今天", now).unwrap().from + 13 * 60 * 60 * 1000;
        db.import_replay(&corpus, noon).unwrap();
        let query = "今天找客服電話";
        let original = db
            .chapters_for_question(query, noon + corpus.duration_ms)
            .unwrap()
            .unwrap()
            .1;
        assert!(!original.is_empty(), "對照組必須真的有章節答案");
        let result = RetrievalProfile::TextFactsAndSession
            .retrieve_at(
                &mut db,
                query,
                RetrievalLimits::same(5),
                noon + corpus.duration_ms,
            )
            .unwrap();
        assert!(
            result.answers.is_empty(),
            "既有章節已能回答，不可加入放寬後排在前面的 facts"
        );
        assert_eq!(
            format!("{:?}", result.activities),
            format!("{original:?}"),
            "既有章節內容和排名不能變"
        );
        assert_eq!(result.searched, None, "沿用原查詢的章節不宣告改字");
    }

    #[test]
    fn spoken_prefix_must_not_remain_a_required_fact_topic() {
        let mut db = db_with_bill();
        assert_eq!(question::shape("找客服電話"), Shape::Keywords);
        assert_eq!(question::terms("找客服電話"), "找客服電話");
        assert_eq!(
            crate::facts::topic_constraint("找客服電話").as_deref(),
            Some("找客服")
        );
        assert_eq!(
            crate::facts::topic_constraint("幫我找客服電話").as_deref(),
            Some("客服")
        );
        assert_eq!(
            crate::db::fts_query(question::terms("查 ERR_DEPLOY_42")),
            "\"查\" AND \"ERR_DEPLOY_42\""
        );
        let result = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "找客服電話", 5)
            .unwrap();
        assert_eq!(
            result.answers.len(),
            1,
            "口語前綴『找』殘留在 facts 必要主題『找客服』；原查詢空手後應以『客服電話』重查"
        );
    }

    #[test]
    fn phrasing_reports_actual_terms_even_when_the_second_lookup_is_empty() {
        let mut db = db_with_bill();
        for query in [
            "找客服電話",
            "查客服電話",
            "打客服電話",
            "我打客服電話",
            "我要打客服電話",
        ] {
            let result = RetrievalProfile::TextAndFacts
                .retrieve(&mut db, query, 5)
                .unwrap();
            assert_eq!(
                result.answers[0].latest.raw, "0800-000-123",
                "{query}: 放寬後仍查同一支電話"
            );
            assert_eq!(
                result.searched,
                Some(SearchAdjustment::Relaxed("客服電話".into())),
                "{query}: 要呈現實際放寬的字"
            );
        }
        for query in [
            "查 ERR_DEPLOY_42",
            "查一下 ERR_DEPLOY_42",
            "幫我找 ERR_DEPLOY_42",
        ] {
            let result = RetrievalProfile::TextAndFacts
                .retrieve(&mut db, query, 5)
                .unwrap();
            assert!(
                result.hits.is_empty() && result.answers.is_empty(),
                "fixture 沒有錯誤碼，不可拿電話作答"
            );
            assert_eq!(result.searched, None, "全部零筆不重試");
        }
    }

    #[test]
    fn phrasing_never_replaces_existing_facts_or_text() {
        let mut db = db_with_bill();
        for query in ["客服電話", "幫我找客服電話"] {
            let result = RetrievalProfile::TextAndFacts
                .retrieve(&mut db, query, 5)
                .unwrap();
            let original = answers_during(&db, query, 5, None).unwrap();
            assert_eq!(
                format!("{:?}", result.answers),
                format!("{:?}", original.items),
                "{query}: 既有 facts 不可替換、重排或改出處"
            );
            assert_eq!(
                result.terms.as_deref(),
                Some(query),
                "{query}: 已命中就不改查詢"
            );
            assert_eq!(result.searched, None, "{query}: 沿用原字不多說一句");
        }
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 200, "找客服電話").unwrap();
        db.remember_told(&privacy, 300, "客服電話").unwrap();
        let original = db.search("找客服電話", 6).unwrap();
        for profile in [RetrievalProfile::TextOnly, RetrievalProfile::TextAndFacts] {
            let result = profile.retrieve(&mut db, "找客服電話", 5).unwrap();
            assert_eq!(
                format!("{:?}", result.hits),
                format!("{original:?}"),
                "原文已命中不可放寬，否則會帶入較新的別筆文字"
            );
            assert!(
                result.answers.is_empty(),
                "不能替原有文字結果增加放寬的 facts"
            );
            assert_eq!(result.searched, None, "原文命中不宣告改字");
        }
    }

    #[test]
    fn phrasing_keeps_the_original_calendar_window() {
        let mut db = db_with_bill();
        let result = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "昨天查客服電話", RetrievalLimits::same(5), 200)
            .unwrap();
        assert!(
            result.answers.is_empty() && result.hits.is_empty(),
            "昨天不能拿到今天的電話"
        );
        assert_eq!(
            result.searched,
            Some(SearchAdjustment::Relaxed("客服電話".into())),
            "帶日期的原查詢空手後也有實際比對字"
        );
    }

    #[test]
    fn facts_add_the_synonym_answer_without_changing_the_text_baseline() {
        let mut db = db_with_bill();
        let text = RetrievalProfile::TextOnly
            .retrieve(&mut db, "電話是什麼", 5)
            .expect("text");
        let facts = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "電話是什麼", 5)
            .expect("facts");
        assert!(text.answers.is_empty());
        assert!(text.hits.is_empty(), "螢幕上沒有『電話』兩字");
        assert_eq!(facts.answers.len(), 1);
        assert_eq!(facts.answers[0].latest.raw, "0800-000-123");
    }

    #[test]
    fn recent_questions_are_the_same_in_both_profiles() {
        let mut db = db_with_bill();
        let text = RetrievalProfile::TextOnly
            .retrieve(&mut db, "剛剛發生什麼事", 5)
            .expect("text");
        let facts = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "剛剛發生什麼事", 5)
            .expect("facts");
        assert_eq!(text.shape, Shape::Recent);
        assert!(text.answers.is_empty() && facts.answers.is_empty());
        assert_eq!(
            text.hits.iter().map(|hit| hit.chunk_id).collect::<Vec<_>>(),
            facts
                .hits
                .iter()
                .map(|hit| hit.chunk_id)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn calendar_questions_list_the_window_instead_of_searching_time_words() {
        use crate::model::{FocusSnapshot, FrameCapture, OcrBlock};
        use chrono::{Local, TimeZone};

        let now = Local
            .with_ymd_and_hms(2026, 8, 26, 15, 30, 0)
            .single()
            .expect("local")
            .timestamp_millis();
        let yesterday_15 = Local
            .with_ymd_and_hms(2026, 8, 25, 15, 0, 0)
            .single()
            .expect("local")
            .timestamp_millis();

        let mut db = Db::open_in_memory().expect("db");
        let session = db.start_session("test", "test").expect("session");
        db.insert_frame(
            session,
            &FrameCapture {
                assistive: Vec::new(),
                ts: yesterday_15,
                monitor: 0,
                width: 800,
                height: 600,
                dhash: 1,
                image: None,
                image_ext: "png",
                ocr: vec![OcrBlock {
                    text: "SQLite user_version".into(),
                    x: 0,
                    y: 0,
                    w: 300,
                    h: 20,
                    confidence: 1.0,
                }],
                focus: FocusSnapshot {
                    app_id: Some("chrome.exe".into()),
                    window_title: Some("SQLite 文件".into()),
                    ..FocusSnapshot::default()
                },
            },
            None,
            0,
        )
        .expect("frame");

        let got = RetrievalProfile::TextOnly
            .retrieve_at(&mut db, "我昨天下午在弄什麼", RetrievalLimits::same(5), now)
            .expect("range");
        assert_eq!(got.shape, Shape::Range);
        assert!(got.terms.is_none(), "日曆題沒有拿字去比對");
        assert_eq!(got.hits.len(), 1, "那段時間的原文要列得出來");
        assert!(got.hits[0].text.contains("SQLite"));
    }

    #[test]
    fn dated_keywords_select_yesterdays_evidence_before_limiting_results() {
        use chrono::{Local, TimeZone};

        let now = Local
            .with_ymd_and_hms(2026, 9, 20, 15, 0, 0)
            .single()
            .expect("local")
            .timestamp_millis();
        let range = question::time_range("昨天", now).expect("yesterday");
        let mut db = Db::open_in_memory().expect("db");
        let session = db.start_session("test", "test").expect("session");
        let mut expected_source = None;
        for (ts, phone) in [
            (range.from - 1, "0800-000-123"),
            (range.from, "0800-000-123"),
            (range.from + 1_200_000, "0800-000-123"),
            (range.to, "0800-000-123"),
            (now, "0800-000-123"),
            (now + 1, "0800-000-124"),
            (now + 2, "0800-000-125"),
            (now + 3, "0800-000-126"),
        ] {
            let inserted = db
                .insert_frame(
                    session,
                    &FrameCapture {
                        assistive: Vec::new(),
                        ts,
                        monitor: 0,
                        width: 800,
                        height: 600,
                        dhash: 1,
                        image: None,
                        image_ext: "png",
                        ocr: vec![OcrBlock {
                            text: format!("帳單客服專線 ID {phone}"),
                            x: 0,
                            y: 0,
                            w: 300,
                            h: 20,
                            confidence: 1.0,
                        }],
                        focus: FocusSnapshot::default(),
                    },
                    None,
                    0,
                )
                .expect("frame");
            if ts == range.from + 1_200_000 {
                expected_source = Some(inserted.0);
            }
        }

        // 兩字中文、長中文、短英文整詞與數字子字串涵蓋四條取證路徑。
        // 今天的同文紀錄必須在 LIMIT 前排除，不能先取一筆再 retain。
        for query in ["昨天帳單", "昨天客服專線", "昨天 ID", "昨天 80"] {
            let got = RetrievalProfile::TextAndFacts
                .retrieve_at(&mut db, query, RetrievalLimits::same(1), now)
                .expect("retrieval");
            assert_eq!(got.hits.len(), 1, "{query}");
            assert_eq!(got.hits[0].ts, range.from + 1_200_000, "{query}");
            assert_eq!(got.hits[0].frame_id, expected_source, "仍保留同筆畫面出處");
            assert!(got.hits_truncated, "昨天還有第二筆原文");
        }

        let got = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "昨天電話", RetrievalLimits::same(1), now)
            .expect("facts");
        assert_eq!(got.answers.len(), 1);
        assert_eq!(got.answers[0].latest.ts, range.from + 1_200_000);
        assert_eq!(got.answers[0].latest.frame_id, expected_source);
        assert_eq!(got.answers[0].sightings, 2, "只數問句時間內的目擊");
        assert!(!got.answers_truncated, "重複目擊不是多一個答案");

        for query in ["帳單", "今天帳單"] {
            let rewritten = RetrievalProfile::TextAndFacts
                .retrieve_for_question_at(&mut db, query, "昨天帳單", RetrievalLimits::same(1), now)
                .expect("rewritten retrieval");
            assert_eq!(rewritten.hits.len(), 1);
            assert_eq!(
                rewritten.hits[0].ts,
                range.from + 1_200_000,
                "改寫成 {query} 也不能丟掉原問句的昨天"
            );
        }

        let undated = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "電話", RetrievalLimits::same(1), now)
            .expect("undated");
        assert_eq!(
            undated.answers[0].latest.ts,
            now + 3,
            "沒有指定日期仍取最新出處"
        );

        for query in ["前天早上客服專線", "前天早上電話"] {
            let missing = RetrievalProfile::TextAndFacts
                .retrieve_at(&mut db, query, RetrievalLimits::same(1), now)
                .expect("no match");
            assert!(missing.time_range.is_some());
            assert!(
                missing.hits.is_empty() && missing.answers.is_empty(),
                "{query} 沒有命中不能放寬成所有日期"
            );
        }
    }

    /// `remember_told` 把那句話的時間記成呼叫端給的 `now`。
    /// 關鍵字題的時間窗會套在這筆上，沒有另開一條 told 規則。
    /// 窗裡有現在（今天、這禮拜）就找得到；窗在現在之前（昨天、上禮拜）就找不到。
    /// 沒有時間詞的同一句不受窗限制。關掉再開同一顆檔案，那筆還在。
    #[test]
    fn told_now_is_inside_today_and_outside_last_week() {
        use crate::model::SourceKind;
        use chrono::{Local, TimeZone};

        let now = Local
            .with_ymd_and_hms(2026, 9, 23, 15, 0, 0)
            .single()
            .expect("local")
            .timestamp_millis();
        let text = "客服電話 0800-111-222";
        let privacy = crate::config::PrivacyConfig::default();
        assert!(privacy.remember_told);

        let last = question::time_range("上禮拜的客服電話", now).expect("上禮拜");
        let yesterday = question::time_range("昨天的客服電話", now).expect("昨天");
        let today = question::time_range("今天的客服電話", now).expect("今天");
        let this_week = question::time_range("這禮拜的客服電話", now).expect("這禮拜");
        assert!(
            now < last.from || now >= last.to,
            "now={now} 必須在上禮拜 [{}, {}) 外面",
            last.from,
            last.to
        );
        assert!(
            now < yesterday.from || now >= yesterday.to,
            "now={now} 必須在昨天 [{}, {}) 外面",
            yesterday.from,
            yesterday.to
        );
        assert!(now >= today.from && now < today.to, "今天必須含現在");
        assert!(
            now >= this_week.from && now < this_week.to,
            "這禮拜必須含現在"
        );
        assert_eq!(question::terms("上禮拜的客服電話"), "客服電話");
        assert_eq!(question::shape("上禮拜的客服電話"), Shape::Keywords);

        let dir =
            std::env::temp_dir().join(format!("sister-a156-told-{}-{}", std::process::id(), now));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp");
        let path = dir.join("sister.db");
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir);

        {
            let mut db = Db::open(&path).expect("open");
            let id = db
                .remember_told(&privacy, now, text)
                .expect("remember")
                .expect("id");
            assert!(id > 0);
        }
        let mut db = Db::open(&path).expect("reopen");
        let kept = db.search("客服電話", 5).expect("search after reopen");
        assert_eq!(kept.len(), 1, "重開之後同一題要找得到");
        assert_eq!(kept[0].text, text);
        assert_eq!(kept[0].ts, now);
        assert_eq!(kept[0].source_kind, SourceKind::Told);

        let undated = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "客服電話", RetrievalLimits::same(5), now)
            .expect("undated");
        assert!(undated.time_range.is_none());
        assert_eq!(undated.hits.len(), 1);

        let today_hit = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "今天的客服電話", RetrievalLimits::same(5), now)
            .expect("today");
        assert_eq!(today_hit.hits.len(), 1, "今天含現在，不該被時間窗擋掉");
        assert_eq!(today_hit.hits[0].source_kind, SourceKind::Told);

        let week_hit = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "這禮拜的客服電話", RetrievalLimits::same(5), now)
            .expect("this week");
        assert_eq!(week_hit.hits.len(), 1, "這禮拜含現在，不該被時間窗擋掉");

        let last_hit = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "上禮拜的客服電話", RetrievalLimits::same(5), now)
            .expect("last week");
        assert!(last_hit.time_range.is_some());
        assert!(
            last_hit.hits.is_empty() && last_hit.answers.is_empty(),
            "上禮拜不含現在，剛記住的那筆被時間窗擋掉"
        );

        let yesterday_hit = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "昨天的客服電話", RetrievalLimits::same(5), now)
            .expect("yesterday");
        assert!(
            yesterday_hit.hits.is_empty() && yesterday_hit.answers.is_empty(),
            "昨天不含現在"
        );

        let recent = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "剛剛發生什麼事", RetrievalLimits::same(5), now)
            .expect("recent");
        assert_eq!(recent.shape, Shape::Recent);
        assert!(recent.time_range.is_none());
        assert!(
            recent.hits.iter().any(|hit| hit.text == text),
            "剛剛沒有日曆窗，最新那筆就是剛記住的"
        );

        let last_range = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "上禮拜", RetrievalLimits::same(5), now)
            .expect("range");
        assert_eq!(last_range.shape, Shape::Range);
        assert!(last_range.hits.iter().all(|hit| hit.text != text));

        let this_range = RetrievalProfile::TextAndFacts
            .retrieve_at(&mut db, "這禮拜", RetrievalLimits::same(5), now)
            .expect("this week range");
        assert_eq!(this_range.shape, Shape::Range);
        assert!(
            this_range.hits.iter().any(|hit| hit.text == text),
            "這禮拜的日曆窗含現在，chunks_in_range 會列出剛記住的那筆"
        );

        eprintln!(
            "a156 told_now now={now} last_week=[{}, {}) yesterday=[{}, {}) today=[{}, {}) this_week=[{}, {}) reopen_hits={} today_hits={} this_week_hits={} last_week_hits={} yesterday_hits={} recent_has_told={} last_range_hits={} this_range_has_told={}",
            last.from,
            last.to,
            yesterday.from,
            yesterday.to,
            today.from,
            today.to,
            this_week.from,
            this_week.to,
            kept.len(),
            today_hit.hits.len(),
            week_hit.hits.len(),
            last_hit.hits.len(),
            yesterday_hit.hits.len(),
            recent.hits.iter().any(|hit| hit.text == text),
            last_range.hits.len(),
            this_range.hits.iter().any(|hit| hit.text == text),
        );
    }

    #[test]
    fn session_profile_returns_activities_the_text_profile_does_not() {
        use crate::model::{FocusEvent, FocusKind, FocusSnapshot};
        use chrono::{Local, TimeZone};

        let now = Local
            .with_ymd_and_hms(2026, 8, 26, 15, 30, 0)
            .single()
            .expect("local")
            .timestamp_millis();
        let t0 = Local
            .with_ymd_and_hms(2026, 8, 25, 13, 0, 0)
            .single()
            .expect("local")
            .timestamp_millis();

        let mut db = Db::open_in_memory().expect("db");
        let session = db.start_session("test", "test").expect("session");
        let min = 60_000i64;
        for (ts, app, title) in [
            (t0, "code.exe", "db.rs — AI-Sister"),
            (t0 + 45 * min, "chrome.exe", "SQLite user_version 文件"),
            (t0 + 70 * min, "notion.exe", "週報"),
            (t0 + 115 * min, "notion.exe", "週報"),
        ] {
            db.insert_focus(
                session,
                &FocusEvent {
                    ts,
                    kind: FocusKind::Focus,
                    snapshot: FocusSnapshot {
                        app_id: Some(app.into()),
                        window_title: Some(title.into()),
                        ..FocusSnapshot::default()
                    },
                },
            )
            .expect("focus");
        }

        let text = RetrievalProfile::TextOnly
            .retrieve_at(&mut db, "我昨天下午在弄什麼", RetrievalLimits::same(5), now)
            .expect("text");
        assert!(text.activities.is_empty(), "文字配置不進章節");

        let session = RetrievalProfile::TextFactsAndSession
            .retrieve_at(&mut db, "我昨天下午在弄什麼", RetrievalLimits::same(5), now)
            .expect("session");
        assert_eq!(session.activities.len(), 3, "三件事");
        assert_eq!(
            session
                .activities
                .iter()
                .map(|a| a.segment_count)
                .collect::<Vec<_>>(),
            vec![5, 3, 5]
        );
    }

    #[test]
    fn unchanged_and_too_long_are_not_nothing_seen() {
        let mut db = db_with_bill();
        assert_eq!(
            db.indexed_candidate("客服").unwrap(),
            IndexedCandidate::Unchanged
        );
        assert_eq!(
            db.indexed_candidate("沒看過").unwrap(),
            IndexedCandidate::NoneSeen
        );
        assert_eq!(
            db.indexed_candidate("請問客服").unwrap(),
            kept("客服", "請問客服".len())
        );
        let within = format!("{}客服", "啊".repeat(126));
        assert_eq!(within.chars().count(), 128);
        assert_eq!(
            db.indexed_candidate(&within).unwrap(),
            kept("客服", within.len())
        );
        let over = format!("{}客服", "啊".repeat(127));
        assert_eq!(over.chars().count(), 129);
        assert_eq!(
            db.indexed_candidate(&over).unwrap(),
            IndexedCandidate::TooLong
        );
        let result = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, &over, 5)
            .unwrap();
        assert_eq!(result.searched, None, "太長沒檢查，不放寬");
    }

    #[test]
    fn trailing_relaxation_pays_the_documented_cost() {
        let corpus: crate::replay::Corpus = serde_json::from_str(include_str!(
            "../../../scenarios/recall-baseline.corpus.json"
        ))
        .unwrap();
        let mut db = Db::open_in_memory().unwrap();
        db.import_replay(&corpus, 100).unwrap();

        assert_eq!(
            db.indexed_candidate("電信帳戶").unwrap(),
            kept("電信帳", "電信帳".len())
        );
        let clean = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "電信帳", 5)
            .unwrap();
        assert!(clean.searched.is_none() && !clean.hits.is_empty());
        let cut = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "電信帳戶", 5)
            .unwrap();
        assert_eq!(
            cut.searched,
            Some(SearchAdjustment::Relaxed("電信帳".into()))
        );
        assert_eq!(format!("{:?}", cut.hits), format!("{:?}", clean.hits));

        let clean = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "部署失敗", 5)
            .unwrap();
        assert!(clean.searched.is_none() && !clean.hits.is_empty());
        let shrunk = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "部署失敗 退款流程", 5)
            .unwrap();
        assert_eq!(
            shrunk.searched,
            Some(SearchAdjustment::Relaxed("部署失敗".into()))
        );
        assert_eq!(format!("{:?}", shrunk.hits), format!("{:?}", clean.hits));
        assert_eq!(
            format!("{:?}", shrunk.answers),
            format!("{:?}", clean.answers)
        );
    }

    /// 「敗是」在別的句子裡看過。索引那一圈會把「部署失敗是」整段留下；
    /// 再跑一次 terms 才把尾端的「是」剝掉。
    #[test]
    fn relax_peel_drops_a_seen_boundary_filler() {
        let mut db = Db::open_in_memory().unwrap();
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 100, "部署失敗的紀錄").unwrap();
        db.remember_told(&privacy, 200, "打敗是另一件事").unwrap();
        assert!(
            db.indexed_term_exists("敗是").unwrap(),
            "前提：交界雙字「敗是」看過"
        );
        assert_eq!(
            db.indexed_candidate("部署失敗是").unwrap(),
            IndexedCandidate::Unchanged,
            "前提：索引不會自己把看過的「是」拿掉"
        );

        let result = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "部署失敗是什麼原因", 5)
            .unwrap();
        assert_eq!(
            result.searched,
            Some(SearchAdjustment::Relaxed("部署失敗".into()))
        );
        assert!(
            result
                .hits
                .iter()
                .any(|hit| hit.text.contains("部署失敗的紀錄")),
            "{:?}",
            result.hits
        );
        assert!(
            result.hits.iter().all(|hit| !hit.text.contains("打敗是")),
            "不該改去找那句只為了讓「敗是」看過的話: {:?}",
            result.hits
        );
    }

    /// `showtime` 裡的 how 不是獨立的問句詞。不看邊界的話會從 h 切開，
    /// 候選變成「部署失敗」。
    #[test]
    fn relax_peel_does_not_cut_how_inside_show() {
        let mut db = Db::open_in_memory().unwrap();
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 100, "部署失敗 showtime")
            .unwrap();
        let result = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "部署失敗 showtime 怎麼辦", 5)
            .unwrap();
        assert_eq!(
            result.searched,
            Some(SearchAdjustment::Relaxed("部署失敗 showtime".into())),
            "show 裡的 how 不是問句詞"
        );
        assert!(
            result
                .hits
                .iter()
                .any(|hit| hit.text.contains("部署失敗 showtime")),
            "{:?}",
            result.hits
        );
    }

    /// 問句詞清單的代價。數字寫在 `retry_candidate` 上面，這裡把量到的結果釘住。
    #[test]
    fn relax_peel_pays_the_measured_cost() {
        let mut db = db_with_bill();
        let cut = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "客服怎麼打電話", 5)
            .unwrap();
        assert_eq!(cut.searched, Some(SearchAdjustment::Relaxed("客服".into())));
        assert!(
            cut.answers.is_empty(),
            "「電話」在問句詞後面，跟著被丟掉，facts 沒有種類: {:?}",
            cut.answers
        );
        assert_eq!(cut.hits.len(), 1, "{:?}", cut.hits);
        assert_eq!(cut.hits[0].text, "客服專線 0800-000-123");

        let missing = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "這個東西是什麼", 5)
            .unwrap();
        assert_eq!(missing.terms.as_deref(), Some("東西"));
        assert_eq!(missing.searched, None);
        assert!(missing.answers.is_empty() && missing.hits.is_empty());

        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 200, "這個東西在桌上").unwrap();
        let seen = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "這個東西是什麼", 5)
            .unwrap();
        assert_eq!(seen.terms.as_deref(), Some("東西"));
        assert_eq!(seen.searched, None, "第一次就用「東西」找到，不再放寬");
        assert!(
            seen.hits
                .iter()
                .any(|hit| hit.text.contains("這個東西在桌上")),
            "{:?}",
            seen.hits
        );

        let ordinary = RetrievalProfile::TextAndFacts
            .retrieve(&mut db, "這個東西怎麼用", 5)
            .unwrap();
        assert_eq!(
            ordinary.searched,
            Some(SearchAdjustment::Relaxed("東西".into()))
        );
        assert!(
            ordinary
                .hits
                .iter()
                .any(|hit| hit.text.contains("這個東西在桌上")),
            "{:?}",
            ordinary.hits
        );
    }

    /// 「所以」拿掉之後還有「我想問」。只剝一次、不回頭跑 [`question::terms`]，
    /// 「我」還擋在「想問」前面，剝完不是「部署失敗」。
    #[test]
    fn stacked_spoken_lead_ins_peel_to_the_topic() {
        assert_eq!(peel_retry_terms("所以我想問為什麼部署失敗"), "部署失敗");
        // 「想請問」整段在表上。表裡沒有哪個詞是另一個詞的開頭，所以這一條
        // 不守「同一位置取最長」；那一行現在沒有例子可以測。
        assert_eq!(peel_retry_terms("想請問為什麼部署失敗"), "部署失敗");
        // 「到」是虛字。先跑 terms 再認開頭，會把「到底」吃成「底」。
        assert_eq!(peel_retry_terms("到底為什麼部署失敗"), "部署失敗");
    }

    /// `butter`／`sonic`／`thence` 的開頭幾個字母不是獨立的 but／so／then。
    #[test]
    fn english_lead_in_does_not_strip_inside_a_longer_token() {
        assert_eq!(
            peel_retry_terms("butter 為什麼部署失敗"),
            "butter",
            "but 沒有切在 butter 裡面"
        );
        assert_eq!(
            peel_retry_terms("sonic 怎麼辦"),
            "sonic",
            "so 沒有切在 sonic 裡面"
        );
        assert_eq!(
            peel_retry_terms("thence 為什麼部署失敗"),
            "thence",
            "then 沒有切在 thence 裡面"
        );
    }

    /// 類型詞那支邊界認複數 s，也把連字號當邊界。口語開頭借它的話，
    /// `SOS` 會被當成 so，`So-net` 的 So 會被當成口語切掉。
    #[test]
    fn english_lead_in_is_not_a_plural_or_part_of_a_hyphenated_name() {
        assert_eq!(peel_retry_terms("SOS 怎麼回事"), "SOS");
        assert_eq!(peel_retry_terms("So-net 帳單怎麼繳"), "So-net 帳單");
        // 句讀照樣是一個字的結尾。
        assert_eq!(peel_retry_terms("But, why ERR_DEPLOY_42"), "ERR_DEPLOY_42");
    }

    /// 英文問句詞後面緊接的助動詞，和它後面的一個主詞代名詞，都是問法。縮寫、
    /// 彎撇號、前面有口語開頭、後面接中文都一樣。
    #[test]
    fn an_english_inversion_is_how_he_asks() {
        for (query, want) in [
            ("when is ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            ("When Is ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            ("so when is ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            ("please tell me when is ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            ("when is ERR_DEPLOY_42 發生的", "ERR_DEPLOY_42"),
            ("where is月報連結", "月報連結"),
            ("where is the build log?", "build log"),
            ("who is the vendor", "vendor"),
            ("who’s the vendor", "vendor"),
            ("who're the vendors", "vendors"),
            (
                "when'll the release candidate ship",
                "release candidate ship",
            ),
            ("where can I find the build log", "build log"),
            ("where do I find the build log", "build log"),
            ("where’d you find the build log", "build log"),
            ("why isn't the build log uploaded", "build log uploaded"),
            ("why isn’t the build log uploaded", "build log uploaded"),
            ("when cannot the build run", "build run"),
            // 主詞後面的動詞照舊是條件。
            ("what does ERR_DEPLOY_42 mean", "ERR_DEPLOY_42 mean"),
            ("when did they sign the contract", "sign the contract"),
            // 只剩主詞，就沒有東西可找。
            ("when is it", ""),
            ("where is it", ""),
            // 主詞只認代名詞；全大寫的 IT 是部門，不是 it。
            ("when is staging ready", "staging ready"),
            ("when is IT support open", "IT support open"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 接頭前面那一段：接頭要是一整個字，在開頭就沒有前面。
    #[test]
    fn the_part_before_an_english_joint_is_what_he_asked_about() {
        for (text, want) in [
            ("invoice for alpha", Some("invoice")),
            ("the build log FOR alpha", Some("the build log")),
            ("contract  with   vendor", Some("contract")),
            ("部署失敗 in staging", Some("部署失敗")),
            ("format of the log", Some("format")),
            ("format for alpha", Some("format")),
            ("for the vendor", None),
            ("login page", None),
            ("build log", None),
        ] {
            assert_eq!(before_english_joint(text), want, "{text}");
        }
    }

    /// 不是「問句詞＋緊接的助動詞」就不動：問句詞後面先接別的字、開頭不是問句詞、
    /// 問句詞是長字的一部分、is 後面連著底線或連字號。
    #[test]
    fn only_the_auxiliary_right_after_a_question_word_is_how_he_asks() {
        for (query, want) in [
            ("how much is the invoice", "much is the invoice"),
            ("where exactly is the build log", "exactly is the build log"),
            ("Will 的 PR", "Will 的 PR"),
            ("May 的帳單", "May 的帳單"),
            ("whenever is ERR_DEPLOY_42", "whenever is ERR_DEPLOY_42"),
            ("ERR_DEPLOY_42 is when", "ERR_DEPLOY_42 is"),
            ("when is_valid", "is_valid"),
            ("where is-it", "is-it"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 倒裝這一步自己拿掉主詞，不靠後面的 `question::terms`：那裡的虛字表剛好也有
    /// i、you，走完整個 [`peel_retry`] 看不出主詞表少了這兩個。
    #[test]
    fn the_inversion_itself_takes_the_subject() {
        for (query, want) in [
            ("where can I find the build log", Some("find the build log")),
            ("where’d you find the build log", Some("find the build log")),
            ("when did they sign the contract", Some("sign the contract")),
            ("when is ERR_DEPLOY_42", Some("ERR_DEPLOY_42")),
            ("how much is the invoice", None),
        ] {
            assert_eq!(
                strip_english_inversion(query).map(str::trim_start),
                want,
                "{query}"
            );
        }
    }

    #[test]
    fn na_question_words_are_removed_whole() {
        assert_eq!(peel_retry_terms("哪一個客服電話"), "客服電話");
        assert_eq!(peel_retry_terms("哪裡有客服電話"), "客服電話");
    }

    /// 「哪裡」連同前後緊接的問法一起拿掉。每一張表上的每一個字各有一題：少了哪一個，
    /// 那一題就會多剩下問法。
    #[test]
    fn where_takes_the_asking_words_around_it() {
        for (query, want) in [
            ("去哪裡找月報連結", "月報連結"),
            ("去哪裏找月報連結", "月報連結"),
            ("去哪里找月报链接", "月报链接"),
            ("去哪兒找月報連結", "月報連結"),
            ("去哪儿找月报链接", "月报链接"),
            ("去哪邊找月報連結", "月報連結"),
            ("去哪边找月报链接", "月报链接"),
            ("去哪找月報連結", "月報連結"),
            ("月報連結可以到哪裡找", "月報連結"),
            ("月報連結可以在哪裡找到", "月報連結"),
            ("月報連結應該在哪裡找", "月報連結"),
            ("月报链接应该在哪里找", "月报链接"),
            ("月報連結該去哪裡找", "月報連結"),
            ("月报链接该去哪里找", "月报链接"),
            ("哪裡找得到月報連結", "月報連結"),
            ("哪裡看得到月報連結", "月報連結"),
            ("哪裡可以看到月報連結", "月報連結"),
            ("哪裡可以找到月報連結", "月報連結"),
            ("哪裡才能找到月報連結", "月報連結"),
            ("哪裡能找到月報連結", "月報連結"),
            ("在哪裡才找得到月報連結", "月報連結"),
            ("我在哪裡找到月報連結的", "月報連結"),
            // 單獨的「看」不在表上，最後一次 terms 剝掉。
            ("哪裡看月報連結", "月報連結"),
            // 只有問法，什麼都不剩。句尾的「到」在切問法之前已經當虛字剝掉。
            ("哪裡找得到", ""),
            ("哪裡看得到", ""),
            ("哪裡可以看到", ""),
            ("去哪裡找", ""),
            // 後面沒有接找法，「可以」留著。
            ("哪裡可以下載月報", "可以下載月報"),
            // 名詞的最後一個字不在「可以」「應該」「該」裡，照舊留著。
            ("摘要去哪裡找", "摘要"),
            ("晨會在哪裡開", "晨會"),
            ("匯出功能在哪裡找得到", "匯出功能"),
            ("心得在哪裡找得到", "心得"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 說自己怎麼找的整段拿掉：開頭的、結尾的，連同前面先接的「沒」「一直」「還是」。
    /// 每一張表上的每一個字各有一題：少了哪一個，那一題就會多剩下字。
    #[test]
    fn how_he_looked_is_removed_whole() {
        for (query, want) in [
            // 開頭（LOOK_HEADS）。
            ("找不到月報連結", "月報連結"),
            ("找不著月報連結", "月報連結"),
            ("找不着月报链接", "月报链接"),
            ("找得到月報連結嗎", "月報連結"),
            ("找到月報連結了嗎", "月報連結"),
            ("看不到月報連結", "月報連結"),
            ("看得到月報連結嗎", "月報連結"),
            ("看到月報連結了嗎", "月報連結"),
            ("查不到月報連結", "月報連結"),
            ("查得到月報連結嗎", "月報連結"),
            ("查到月報連結了嗎", "月報連結"),
            ("搜不到月報連結", "月報連結"),
            ("搜得到月報連結嗎", "月報連結"),
            ("搜一下月報連結", "月報連結"),
            ("尋找月報連結", "月報連結"),
            ("寻找月报链接", "月报链接"),
            ("想要找月報連結", "月報連結"),
            ("想要看月報連結", "月報連結"),
            ("想要查月報連結", "月報連結"),
            ("我想找月報連結", "月報連結"),
            ("想看月報連結", "月報連結"),
            ("想查月報連結", "月報連結"),
            ("有沒有月報連結", "月報連結"),
            ("有没有月报链接", "月报链接"),
            // 開頭前面先接的（LOOK_HEAD_BEFORES）。
            ("沒有看到月報連結", "月報連結"),
            ("没有看到月报链接", "月报链接"),
            ("沒看到月報連結", "月報連結"),
            ("没看到月报链接", "月报链接"),
            ("能找到月報連結嗎", "月報連結"),
            ("可以查到月報連結嗎", "月報連結"),
            ("怎麼都找不到月報連結", "月報連結"),
            ("一直找不到月報連結", "月報連結"),
            ("還是找不到月報連結", "月報連結"),
            ("还是找不到月报链接", "月报链接"),
            ("還沒看到月報連結", "月報連結"),
            ("还没看到月报链接", "月报链接"),
            // 兩個找法連著，一次拿掉一個；前面的虛字不擋。
            ("有沒有看到月報連結", "月報連結"),
            ("有沒有找到月報連結", "月報連結"),
            ("我看不到月報連結", "月報連結"),
            // 結尾（LOOK_TAILS）。
            ("月報連結找不到", "月報連結"),
            ("月報連結找不著", "月報連結"),
            ("月报链接找不着", "月报链接"),
            ("月報連結找得到嗎", "月報連結"),
            ("月報連結有找到嗎", "月報連結"),
            ("月報連結看不到", "月報連結"),
            ("月報連結看得到嗎", "月報連結"),
            ("月報連結有看到嗎", "月報連結"),
            // 上一列少了結尾的「看到」也一樣：「有」「看」「到」「嗎」全是虛字。
            // 這一列的「沒」不是，少了「看到」會剩「月報連結沒」。
            ("月報連結沒看到", "月報連結"),
            ("月報連結不見了", "月報連結"),
            ("月报链接不见了", "月报链接"),
            ("月報連結有沒有", "月報連結"),
            ("月报链接有没有", "月报链接"),
            // 結尾前面先接的（LOOK_TAIL_BEFORES）。
            ("月報連結還沒找到", "月報連結"),
            ("月报链接还没找到", "月报链接"),
            ("月報連結沒有找到", "月報連結"),
            ("月报链接没有找到", "月报链接"),
            ("月報連結沒找到", "月報連結"),
            ("月报链接没找到", "月报链接"),
            ("月報連結一直找不到", "月報連結"),
            ("月報連結還是找不到", "月報連結"),
            ("月报链接还是找不到", "月报链接"),
            ("月報連結還是沒找到", "月報連結"),
            // 問句詞拿掉之後才露出來的。
            ("為什麼找不到月報連結", "月報連結"),
            ("怎麼沒看到月報連結", "月報連結"),
            ("為什麼我看不到月報連結", "月報連結"),
            ("月報連結找不到怎麼辦", "月報連結"),
            // 「哪裡」後面的找法歸「哪裡」：結尾那一步不先拿。
            ("月報連結可以在哪裡找到", "月報連結"),
            ("月報連結在哪裡可以找到", "月報連結"),
            ("月報連結哪裡看得到", "月報連結"),
            // 只有找法，什麼都不剩。
            ("找不到", ""),
            ("有沒有", ""),
            ("不見了", ""),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 請她幫忙找的整段拿掉，連同前面的「能不能」「麻煩你」「請」。每一張表上的每一個字
    /// 各有一題：少了哪一個，那一題就會多剩下字。
    #[test]
    fn a_request_to_help_look_is_removed_whole() {
        for (query, want) in [
            // 幫忙的說法（HELP_ASKS）。
            ("幫我搜一下月報連結", "月報連結"),
            ("帮我找月报链接", "月报链接"),
            ("幫忙找月報連結", "月報連結"),
            ("帮忙找月报链接", "月报链接"),
            ("替我找月報連結", "月報連結"),
            // 後面的找法（HELP_LOOKS）。兩個字的只給結尾用。
            ("月報連結幫我找找", "月報連結"),
            ("月報連結可以幫我找出來嗎", "月報連結"),
            ("月報連結幫我找到了嗎", "月報連結"),
            ("月報連結幫我查查", "月報連結"),
            ("月報連結幫我查詢一下", "月報連結"),
            ("月报链接帮我查询一下", "月报链接"),
            ("月報連結幫忙查一下", "月報連結"),
            ("月報連結幫我搜尋一下", "月報連結"),
            ("月报链接帮我搜寻一下", "月报链接"),
            ("月报链接帮我搜索一下", "月报链接"),
            ("幫我翻一下月報連結", "月報連結"),
            ("月報連結幫我翻翻", "月報連結"),
            // 「查到」不在表上：「到」是虛字。
            ("月報連結幫我查到了嗎", "月報連結"),
            // 開頭取最短的：第二個字可能是名詞的第一個字。是找法的一部分的，留給索引
            // 那一步拿掉（「詢月」沒看過）。
            ("可以幫我找出差報告嗎", "出差報告"),
            ("幫我查詢價單", "詢價單"),
            ("幫我查詢月報連結", "詢月報連結"),
            // 開頭前面先接的客氣話（LOOK_HEAD_BEFORES）。
            ("能不能幫我找月報連結", "月報連結"),
            ("能幫我找月報連結嗎", "月報連結"),
            ("可不可以幫我找月報連結", "月報連結"),
            ("可以幫我找月報連結嗎", "月報連結"),
            ("能不能找到月報連結", "月報連結"),
            ("可不可以找到月報連結", "月報連結"),
            ("麻煩你幫我找月報連結", "月報連結"),
            ("麻煩妳幫我查一下月報連結", "月報連結"),
            ("麻烦你帮我找月报链接", "月报链接"),
            ("麻煩幫我找月報連結", "月報連結"),
            ("麻烦帮我找月报链接", "月报链接"),
            ("請你幫我找月報連結", "月報連結"),
            ("請妳幫我找月報連結", "月報連結"),
            ("请你帮我找月报链接", "月报链接"),
            ("請幫忙找月報連結", "月報連結"),
            ("请帮忙找月报链接", "月报链接"),
            ("可以請你幫我找月報連結嗎", "月報連結"),
            ("妳可以幫我找月報連結嗎", "月報連結"),
            // 結尾前面先接的客氣話（LOOK_TAIL_BEFORES）。
            ("月報連結能不能幫我找", "月報連結"),
            ("月報連結可不可以幫我找", "月報連結"),
            ("月報連結可以找到嗎", "月報連結"),
            ("月報連結麻煩你幫我找一下", "月報連結"),
            ("月報連結麻煩妳幫我查一下", "月報連結"),
            ("月报链接麻烦你帮我找一下", "月报链接"),
            ("月報連結麻煩幫我找一下", "月報連結"),
            ("月报链接麻烦帮我找一下", "月报链接"),
            ("月報連結請你幫我找一下", "月報連結"),
            ("月報連結請妳幫我找一下", "月報連結"),
            ("月报链接请你帮我找一下", "月报链接"),
            ("月報連結妳可以幫我找嗎", "月報連結"),
            // 只有請她幫忙，什麼都不剩。
            ("可以幫我找嗎", ""),
            ("麻煩妳幫我查一下", ""),
            ("幫我看一下這個", ""),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 英文請她幫忙找的整段拿掉：「can you」「please」「help me」後面接找法。每一張表上的
    /// 每一個字各有一題。
    #[test]
    fn an_english_request_to_look_is_removed_whole() {
        for (query, want) in [
            // 開頭的 can you（ENGLISH_REQUEST_AUXILIARIES）。
            ("can you find the build log", "build log"),
            ("could you find the build log", "build log"),
            ("would you look up ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            ("will you search for the build log", "build log"),
            // please、help、help me，不管順序、可以接好幾段。
            ("please search for the build log", "build log"),
            ("help me find the build log", "build log"),
            ("help find the build log", "build log"),
            ("can you help me find the build log", "build log"),
            (
                "could you please help me look up ERR_DEPLOY_42",
                "ERR_DEPLOY_42",
            ),
            ("can you please find the build log", "build log"),
            ("please can you find the build log", "build log"),
            // 找法（ENGLISH_LOOKS）。
            ("can you look up ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            ("could you look for the build log", "build log"),
            ("can you pull up the build log", "build log"),
            ("can you search the build log", "build log"),
            ("can you locate the build log", "build log"),
            ("can you show me the build log", "build log"),
            // 前面沒有 can you、please、help，只收兩個字的找法。
            ("look up ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            ("look for the build log", "build log"),
            ("search for the build log", "build log"),
            ("pull up the build log", "build log"),
            // 句首大寫也一樣。
            ("Can you find the build log", "build log"),
            ("Please search for the build log", "build log"),
            ("Help me find the build log", "build log"),
            ("Look up ERR_DEPLOY_42", "ERR_DEPLOY_42"),
            // 後面接中文也一樣。
            ("can you find 月報連結", "月報連結"),
            ("can you find月報連結", "月報連結"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 單獨的 search 常是名詞的頭；can、Will 後面不是 you、後面沒有接找法的，照舊留著。
    #[test]
    fn english_that_only_starts_like_a_request_is_kept() {
        for (query, want) in [
            ("search results", "search results"),
            ("search history", "search history"),
            ("Will find the build log", "Will find the build log"),
            (
                "can you remember the meeting",
                "can you remember the meeting",
            ),
            ("help desk", "help desk"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 單獨的「找」「看」「查」「搜」、「查詢」「搜尋」、「看過」「查過」都常是名詞的一部分；
    /// 結尾不收「查」和單獨的「都」「還」「能」「請」。這些照舊留著。
    #[test]
    fn a_name_that_starts_or_ends_like_looking_is_kept() {
        for (query, want) in [
            ("查詢結果", "查詢結果"),
            ("搜尋欄位", "搜尋欄位"),
            ("查核報告", "查核報告"),
            ("找零錢", "找零錢"),
            ("查過期的發票", "查過期的發票"),
            ("沒有回覆的郵件", "沒有回覆的郵件"),
            ("安全檢查不到", "安全檢查不"),
            ("首都找不到", "首都"),
            ("歸還找不到", "歸還"),
            ("匯出功能找不到", "匯出功能"),
            ("加班申請找不到", "加班申請"),
            // 「幫我」「幫忙」後面沒有接找法、客氣話後面沒有接找法，照舊留著。
            ("幫忙的人", "幫忙的人"),
            ("幫我買咖啡", "幫我買咖啡"),
            ("幫我翻譯月報", "幫我翻譯月報"),
            ("麻煩的月報連結", "麻煩的月報連結"),
            ("請假單", "請假單"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 「哪個地方」整段是問地點的字；「查詢」「搜尋」在「哪裡」後面是找的動作；
    /// 「查得到」「可以查到」切完「哪裡」由找法那一步拿掉。
    #[test]
    fn where_also_takes_which_place_and_searching() {
        for (query, want) in [
            ("哪個地方有月報連結", "月報連結"),
            ("哪个地方有月报链接", "月报链接"),
            ("哪裡查詢月報連結", "月報連結"),
            ("哪裡可以查詢月報連結", "月報連結"),
            ("哪里查询月报链接", "月报链接"),
            ("去哪裡搜尋月報連結", "月報連結"),
            ("去哪里搜寻月报链接", "月报链接"),
            ("哪裡查得到月報連結", "月報連結"),
            ("哪裡可以查到月報連結", "月報連結"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 尾巴的「時間」「原因」前面還有內容才切，可以連著切；有沒有切掉「時間」要
    /// 記下來。不在尾巴、或前面只剩虛字的照舊留著。
    #[test]
    fn a_trailing_time_or_reason_is_cut_only_after_something() {
        for (query, text, when) in [
            ("部署失敗的時間", "部署失敗", true),
            ("部署失敗時間", "部署失敗", true),
            ("部署失敗的時間是幾點", "部署失敗", true),
            ("部署失敗的原因", "部署失敗", false),
            ("部署失敗的原因是什麼", "部署失敗", false),
            ("部署失敗原因的時間", "部署失敗", true),
            ("部署失敗時間的原因", "部署失敗", true),
            ("上次部署失敗的時間", "部署失敗", true),
            ("時間表", "時間表", false),
            ("原因分析", "原因分析", false),
            ("時間", "時間", false),
            ("的時間", "時間", false),
            ("原因", "原因", false),
        ] {
            let peeled = peel_retry(query);
            assert_eq!(
                (peeled.text, peeled.tail_when),
                (text, AsksWhen(when)),
                "{query}"
            );
        }
    }

    /// 整句都是口語開頭。迴圈要結束，而且不能拿其中一個字去放寬。
    #[test]
    fn only_spoken_lead_ins_finish_and_do_not_relax() {
        let mut db = Db::open_in_memory().unwrap();
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 100, "所以為什麼會這樣").unwrap();
        db.remember_told(&privacy, 200, "但是我不知道").unwrap();
        db.remember_told(&privacy, 300, "可是我不想去").unwrap();
        assert_eq!(
            db.indexed_candidate("所以").unwrap(),
            IndexedCandidate::Unchanged,
            "前提：「所以」看過；沒剝乾淨就會被放出去"
        );
        assert_eq!(
            db.indexed_candidate("但是").unwrap(),
            IndexedCandidate::Unchanged,
            "前提：「但是」看過"
        );
        // 「是」是虛字。整句已經夠長時，尾端那個「是」不會被退回來，
        // 「可是」對不到整段，最後剩「可」。迴圈要在這裡停，而且不放寬。
        let peeled = peel_retry_terms("所以但是可是");
        assert!(
            peeled.chars().filter(|c| !c.is_whitespace()).count() < 2,
            "只有口語開頭，剝完不該還有兩個字：「{peeled}」"
        );
        assert_eq!(tries(&db, "所以但是可是"), Vec::<String>::new());
    }

    /// 「回」是索引裡的一個 token，`indexed_candidate` 回 `Unchanged`。
    /// 出口若只寫在 `Changed` 那一臂，這一條會放行。
    #[test]
    fn one_leftover_character_is_not_relaxed_when_the_index_has_seen_it() {
        let mut db = Db::open_in_memory().unwrap();
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 100, "請按 回 上一頁").unwrap();
        assert_eq!(peel_retry_terms("怎麼回事"), "回");
        assert_eq!(
            db.indexed_candidate("回").unwrap(),
            IndexedCandidate::Unchanged,
            "前提：沒有出口的話，「回」會被放出去"
        );
        assert_eq!(tries(&db, "怎麼回事"), Vec::<String>::new());
    }

    /// 「最新」「最後」說的是哪一次，和「上次」一樣在開頭拿掉；整段收的「最新版」
    /// 「最新一份」「最後一次」不會剩下「版」「一份」「一次」。「最早」「第一次」
    /// 「最後一個」不收，開頭以外的也不收。
    #[test]
    fn which_time_at_the_head_is_peeled() {
        for (query, want) in [
            ("最新的月報連結", "月報連結"),
            ("最新月報連結", "月報連結"),
            ("最新版的月報連結", "月報連結"),
            ("最新版本的月報連結", "月報連結"),
            ("最新一版的月報連結", "月報連結"),
            ("最新一期的月報連結", "月報連結"),
            ("最新一份月報連結", "月報連結"),
            ("最新一次的月報連結", "月報連結"),
            ("最後的月報連結", "月報連結"),
            ("最後版本的月報連結", "月報連結"),
            ("最後一版的月報連結", "月報連結"),
            ("最後一期的月報連結", "月報連結"),
            ("最後一份月報連結", "月報連結"),
            ("最後一次看到的月報連結", "月報連結"),
            ("找不到最新的月報連結", "月報連結"),
            ("最早的月報連結", "最早的月報連結"),
            ("第一次看到的月報連結", "第一次看到的月報連結"),
            ("公司最新的月報連結", "公司最新的月報連結"),
            ("最後一個月的帳單", "一個月的帳單"),
        ] {
            assert_eq!(peel_retry_terms(query), want, "{query}");
        }
    }

    /// 最後一個「的」「了」後面那段剝掉虛字還有兩個字以上，而 `end` 前面留不到其中
    /// 兩個字，才算整段拿掉。「目的」「了解」裡的不是接頭；一個字的段不算。
    #[test]
    fn dropping_the_last_piece_is_counted_on_what_follows_the_last_joint() {
        for (text, kept, want) in [
            ("公司的火星", "公司", true),
            ("公司的火星", "公司的", true),
            ("公司的火星", "公司的火", true),
            ("公司的那個火星", "公司的那個", true),
            ("公司的月報的火星", "公司的月報", true),
            ("改了火星", "改了", true),
            ("出差的目的地", "出差", true),
            ("公司的火星", "公司的火星", false),
            ("公司的電信帳戶", "公司的電信帳", false),
            ("部署失敗的話", "部署失敗", false),
            ("部署失敗的目", "部署失敗", false),
            ("月報連結", "月報", false),
        ] {
            assert!(text.starts_with(kept), "前提：「{kept}」是「{text}」的開頭");
            assert_eq!(
                drops_the_last_piece(text, kept.len()),
                want,
                "「{text}」留下「{kept}」"
            );
        }
    }

    /// 「公司」「改了」看過、「火星」沒看過。索引會把「火星」當成沒看過的尾巴拿掉，
    /// 剩下的「公司」「改了」不是他問的東西，這一步不出候選字。下一步切段的每一段都是
    /// 條件，候選字裡還有「火星」，湊不出東西。
    #[test]
    fn a_piece_after_the_last_joint_never_seen_is_not_relaxed_away() {
        let mut db = Db::open_in_memory().unwrap();
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 100, "公司尾牙在週五").unwrap();
        db.remember_told(&privacy, 200, "我改了密碼").unwrap();
        for (query, peeled, left) in [
            ("公司的火星", "公司的火星", "公司"),
            ("誰改了火星", "改了火星", "改了"),
        ] {
            assert_eq!(peel_retry_terms(query), peeled, "{query}");
            assert_eq!(
                db.indexed_candidate(peeled).unwrap(),
                kept(left, left.len()),
                "前提：沒有這道出口，「{query}」會改用「{left}」"
            );
            let plan = relax_plan(&db, query).unwrap().expect("剝完有字");
            assert_eq!(plan.indexed, None, "{query}");
            let tried = tries(&db, query);
            assert!(!tried.is_empty(), "前提：「{query}」還有切段那一步");
            for candidate in tried {
                assert!(
                    candidate.contains("火星"),
                    "「{query}」改用「{candidate}」：他問的東西不見了"
                );
            }
        }
        let plan = relax_plan(&db, "火星的尾牙").unwrap().expect("剝完有字");
        assert_eq!(
            plan.indexed.as_deref(),
            Some("尾牙"),
            "對照：「的」前面沒看過的照舊拿掉"
        );
    }

    /// 「電話」看過，而且是類型詞、沒有主題。沒有出口就會改用「電話」。
    #[test]
    fn a_bare_type_word_is_not_relaxed_when_the_index_has_seen_it() {
        let mut db = Db::open_in_memory().unwrap();
        let privacy = crate::config::PrivacyConfig {
            remember_told: true,
            ..Default::default()
        };
        db.remember_told(&privacy, 100, "晚點打電話給你").unwrap();
        assert_eq!(peel_retry_terms("電話怎麼打"), "電話");
        assert!(
            !crate::facts::kinds_for_query("電話").is_empty(),
            "前提：「電話」是類型詞"
        );
        assert_eq!(
            crate::facts::topic_constraint("電話"),
            None,
            "前提：「電話」沒有主題"
        );
        assert_eq!(
            db.indexed_candidate("電話").unwrap(),
            IndexedCandidate::Unchanged,
            "前提：沒有出口的話，「電話」會被放出去"
        );
        assert_eq!(tries(&db, "電話怎麼打"), Vec::<String>::new());
    }
}
