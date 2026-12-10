//! Conservative workflow completion receipts: no success by transport ACK alone.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum State{Prepared,Submitted,Running,Unknown,VerifiedSuccess,VerifiedFailure,CancelledBeforeSubmit}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Event{Submit,Start,TransportLost,VerifySuccess,VerifyFailure,CancelBeforeSubmit}
impl State{
 pub fn transition(self,event:Event,independent_evidence:bool)->Result<Self,&'static str>{
  match(self,event){
   (State::Prepared,Event::Submit)=>Ok(State::Submitted),
   (State::Submitted,Event::Start)=>Ok(State::Running),
   (State::Submitted|State::Running,Event::TransportLost)=>Ok(State::Unknown),
   (State::Submitted|State::Running|State::Unknown,Event::VerifySuccess) if independent_evidence=>Ok(State::VerifiedSuccess),
   (State::Submitted|State::Running|State::Unknown,Event::VerifyFailure) if independent_evidence=>Ok(State::VerifiedFailure),
   (State::Prepared,Event::CancelBeforeSubmit)=>Ok(State::CancelledBeforeSubmit),
   _=>Err("workflow_transition_denied"),
  }
 }
 pub fn may_submit(self)->bool{self==Self::Prepared}
 pub fn is_terminal(self)->bool{matches!(self,Self::VerifiedSuccess|Self::VerifiedFailure|Self::CancelledBeforeSubmit)}
}
pub fn parse_exit_marker(raw:&str)->Result<i32,&'static str>{
 if raw.len()>64||raw.is_empty(){return Err("invalid_exit_marker")}
 let s=raw.trim();
 if s.is_empty()||s.as_bytes().iter().enumerate().any(|(i,c)|!c.is_ascii_digit()&&!(i==0&&*c==b'-'))||s=="-"{return Err("invalid_exit_marker")}
 s.parse::<i32>().map_err(|_|"invalid_exit_marker")
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn no_replay_after_lost_connection(){
  let s=State::Prepared.transition(Event::Submit,false).unwrap().transition(Event::TransportLost,false).unwrap();
  assert_eq!(s,State::Unknown);assert!(!s.may_submit());
  assert!(s.transition(Event::VerifySuccess,false).is_err());
  assert_eq!(s.transition(Event::VerifySuccess,true),Ok(State::VerifiedSuccess));
 }
 #[test]fn terminal_receipts_immutable(){
  assert!(State::VerifiedSuccess.transition(Event::Submit,true).is_err());
  assert_eq!(State::Prepared.transition(Event::CancelBeforeSubmit,false),Ok(State::CancelledBeforeSubmit));
  assert!(State::Prepared.transition(Event::VerifySuccess,true).is_err());
 }
 #[test]fn bounded_exit_marker(){
  assert_eq!(parse_exit_marker("0\r\n"),Ok(0));assert_eq!(parse_exit_marker("-42"),Ok(-42));
  for s in ["","   ","finished","0;evil","+4","12\n3","-","99999999999999999999999999999"]{assert!(parse_exit_marker(s).is_err(),"{s:?}");}
 }
}