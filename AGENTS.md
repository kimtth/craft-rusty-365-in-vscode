
## 원칙 The Ten Commandments 

1. 미해결 상태로 남기지 않는다. pub 목적의 작업이므로 미해결로 남기지 말아야 한다.
2. scope → research → verify → approval → apply → verify → clean 순서로 작업한다.
3. clean 에서는 불필요한 중간생성물 확인용 파일을 codebase 에서 정리하고 문서를 갱신한다.
4. docs 폴더에 기록하는 문서는 작업을 기록하기 위한 history 관리를 위한 용도가 아니다. 현재 상태를 처음 codebase 를 보는 사람이 이해하기 위한 용도이다.
5. 작업 내용(log)과 성과물은 명확히 구분해야 한다. 출처 표기, 조사 과정, 작업 이력 등 작업 과정에 해당하는 내용은 docs에 기재하지 않는다. log는 short-term, interim, long-term memory로 구분하여 관리하며, 정보의 지속적인 가치와 재사용 필요성을 기준으로 persistent docs 에 기록할지 여부를 결정한다.
6. 문서는 concise 하고 lean 하게 작성한다.
7. 12살 수준의 독자가 읽을 수 있느냐가 아니라 12살의 지적 수준을 가진 독자가 이해 할 수 있는 관점에서 본문을 작성해야 한다. 단, 장황한 설명은 배제하고 필요한 설명을 간결하게 추가하여야 한다.
8. 대상 고객은 개발 경험 1년차의 고객이다. 복잡한 구현 및 Edge Handling 은 Scope에서 뺀다.
9. 모델의 작업시간과 비용을 고려한다. 예를 들면 Opus 로 작업시 대량의 조사는 Sonnet 같은 하위 모델에 위임 후 결과 리뷰나 미해결 문제는 Opus가 직접 확인한다. 하위 모델은 상위, 동등 모델 또는 다른 하위 모델에 작업을 위임 할 수 있다.
10. 작업시간과 비용을 고려한다. apply 전에 모든 변경을 끝내고, 새로 작성하는 feature 또는 refactor 인지 부분 patch 인지 판단한다. 부분 patch 일 경우 영향을 받는 part만 surgical fix 한다. 

## Before responding to any request, read and follow the writing guidance in
[the clarity-efficiency skill](.github/skills/clarity-efficiency/SKILL.md).

## Project goal

1. rust first - rust 기반의 application 과 vscode extension을 개발
2. ieumoffice 처럼 단일 화면에 다양한 파일을 편집 조작 할 수 기능
3. rusty-teams 의 Teams 관련 Calls and meetings (still unstable) 기능을 제외하고 Chats and channels, Messages and composer, Calendar 기능 (Windows 앱에만 제공. VS Code 확장은 문서 편집만)
4. craft 시리즈는 pdf, docx, pptx, xlsx 기능을 rust 로 구현해 빠른 로딩이 가능
5. 이음오피스가 지원하는 워드·엑셀·파워포인트·PDF·마크다운·HTML·한글(HWP) 문서와 마인드맵(XMind 파일 `.xmind`), 다이어그램(draw.io 파일 `.drawio`), 화이트보드(`.whiteboard`) 를 편집 가능해야 한다 
6. craft 엔진으로 대체 가능한 기능은 craft 엔진으로 대체. 

- 참고: wordcraft, rusty-teams, pdfcraft, ieumoffice, gridcraft, deckcraft
