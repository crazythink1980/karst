//! CodeBlock 围栏/缩进代码块规则。

use pulldown_cmark::CodeBlockKind;

use crate::block::state::CodeAcc;

pub(crate) fn new_code_acc(kind: CodeBlockKind) -> CodeAcc {
    let lang = match kind {
        CodeBlockKind::Fenced(lang) => {
            let lang = lang.trim();
            if lang.is_empty() {
                None
            } else {
                Some(lang.to_owned())
            }
        }
        CodeBlockKind::Indented => None,
    };
    CodeAcc {
        lang,
        text: String::new(),
    }
}

pub(crate) fn finish_code(mut code: CodeAcc) -> CodeAcc {
    // CommonMark 代码块内容每行以换行结束；块文本不含末尾换行
    if code.text.ends_with('\n') {
        code.text.pop();
        if code.text.ends_with('\r') {
            code.text.pop();
        }
    }
    code
}
