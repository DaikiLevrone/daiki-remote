//! Deterministic UTF-8 edit planning for authorized developer file mutations.
//! Pure in-memory code: no path, network, process or permission side effects.
pub const MAX_PATCH_BYTES:usize=65_536;
pub const MAX_PATCH_EDITS:usize=32;

#[derive(Debug,Clone,Copy)]
pub struct Edit<'a>{pub old:&'a str,pub new:&'a str}
#[derive(Debug,PartialEq,Eq)]
pub enum PatchError{TooLarge,StaleSnapshot,NoEdits,TooManyEdits,EmptyNeedle,Missing,Ambiguous,Overlapping}
impl PatchError{
 pub fn code(&self)->&'static str{match self{
  Self::TooLarge=>"patch_size_limit",Self::StaleSnapshot=>"stale_snapshot",Self::NoEdits=>"patch_no_edits",
  Self::TooManyEdits=>"patch_too_many_edits",Self::EmptyNeedle=>"patch_empty_needle",Self::Missing=>"patch_missing_match",
  Self::Ambiguous=>"patch_ambiguous_match",Self::Overlapping=>"patch_overlapping_edits"
 }}
}
pub fn plan_patch(current:&str,expected:&str,edits:&[Edit<'_>])->Result<String,PatchError>{
 if current.len()>MAX_PATCH_BYTES||expected.len()>MAX_PATCH_BYTES{return Err(PatchError::TooLarge)}
 if current!=expected{return Err(PatchError::StaleSnapshot)}
 if edits.is_empty(){return Err(PatchError::NoEdits)}
 if edits.len()>MAX_PATCH_EDITS{return Err(PatchError::TooManyEdits)}
 let mut positions=Vec::with_capacity(edits.len());
 for edit in edits{
  if edit.old.is_empty(){return Err(PatchError::EmptyNeedle)}
  if edit.new.len()>MAX_PATCH_BYTES{return Err(PatchError::TooLarge)}
  let mut found=None;
  // char_indices includes overlapping possible matches; str.match_indices does not.
  for (i,_) in current.char_indices(){
   if current[i..].starts_with(edit.old){
    if found.is_some(){return Err(PatchError::Ambiguous)}
    found=Some(i);
   }
  }
  let start=found.ok_or(PatchError::Missing)?;
  positions.push((start,start+edit.old.len(),edit.new));
 }
 positions.sort_by_key(|p|p.0);
 for pair in positions.windows(2){
  if pair[0].1>pair[1].0{return Err(PatchError::Overlapping)}
 }
 let mut result=String::with_capacity(current.len());
 let mut cursor=0usize;
 for (begin,end,replacement) in positions{
  result.push_str(&current[cursor..begin]);
  result.push_str(replacement);
  if result.len()>MAX_PATCH_BYTES{return Err(PatchError::TooLarge)}
  cursor=end;
 }
 result.push_str(&current[cursor..]);
 if result.len()>MAX_PATCH_BYTES{return Err(PatchError::TooLarge)}
 Ok(result)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn original_snapshot_not_cascading(){
  let e=[Edit{old:"one",new:"two"},Edit{old:"two",new:"THREE"}];
  assert_eq!(plan_patch("one two","one two",&e).unwrap(),"two THREE");
 }
 #[test]fn overlapping_matches_rejected(){
  assert_eq!(plan_patch("aaaa","aaaa",&[Edit{old:"aa",new:"x"}]),Err(PatchError::Ambiguous));
  assert_eq!(plan_patch("abcdef","abcdef",&[Edit{old:"bcd",new:"x"},Edit{old:"cde",new:"y"}]),Err(PatchError::Overlapping));
 }
 #[test]fn stale_and_unicode_and_crlf(){
  assert_eq!(plan_patch("hola","old",&[Edit{old:"hola",new:"x"}]),Err(PatchError::StaleSnapshot));
  assert_eq!(plan_patch("ñ=1\r\n","ñ=1\r\n",&[Edit{old:"ñ=1",new:"ñ=42"}]).unwrap(),"ñ=42\r\n");
 }
 #[test]fn limits(){
  assert_eq!(plan_patch("x","x",&[]),Err(PatchError::NoEdits));
  assert_eq!(plan_patch("x","x",&[Edit{old:"",new:"y"}]),Err(PatchError::EmptyNeedle));
  let e=vec![Edit{old:"x",new:"y"};33];
  assert_eq!(plan_patch("x","x",&e),Err(PatchError::TooManyEdits));
  assert_eq!(plan_patch("x","x",&[Edit{old:"x",new:&"z".repeat(MAX_PATCH_BYTES+1)}]),Err(PatchError::TooLarge));
 }
}